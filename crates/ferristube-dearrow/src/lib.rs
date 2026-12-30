mod original;
mod submissions;
mod title;

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use ferristube_extension::{Branding, Choice, Extension, Info, Kind, OptionInfo, Options};
use futures::FutureExt;
use futures::future::BoxFuture;
use moka::future::Cache;
use parking_lot::Mutex;
use reqwest::header::USER_AGENT;
use reqwest::{Client, StatusCode, Url};
use sha2::{Digest, Sha256};
use tokio::sync::Semaphore;

use crate::original::tidy;
use crate::submissions::Chosen;
use crate::title::{Format, format as format_title};

const SERVER: &str = "https://sponsor.ajay.app/api/branding";
const THUMBNAIL_SERVER: &str = "https://dearrow-thumb.ajay.app/api/v1/getThumbnail";
const CLIENT_NAME: &str = "video-client/1.0";
const TIMEOUT: Duration = Duration::from_secs(5);
const REQUESTS_AT_ONCE: usize = 8;
const PAUSE: Duration = Duration::from_secs(30);
const FAILURES_BEFORE_PAUSE: u32 = 3;
const REMEMBERED_PREFIXES: u64 = 2000;
const REMEMBERED_FOR: Duration = Duration::from_secs(30 * 60);

const TITLES: &str = "titles";
const TITLE_FORMAT: &str = "title-format";
const NO_EMOJIS: &str = "no-emojis";
const THUMBNAILS: &str = "thumbnails";
const FRAMES: &str = "frames";

pub static INFO: Info = Info {
    id: "dearrow",
    name: "DeArrow",
    description: "Replaces clickbait titles and thumbnails with ones from other viewers.",
    credit: Some(("DeArrow", "https://dearrow.ajay.app")),
    license: Some(("CC BY-NC-SA 4.0", "https://creativecommons.org/licenses/by-nc-sa/4.0/")),
    is_on_by_default: false,
    options: &[
        OptionInfo { id: TITLES, name: "Replace titles", description: None, kind: Kind::Switch { default: true } },
        OptionInfo {
            id: TITLE_FORMAT,
            name: "Capital letters in titles",
            description: Some("This also changes titles that no viewer has rewritten."),
            kind: Kind::Choice {
                choices: &[
                    Choice { id: "submitted", name: "As written" },
                    Choice { id: "sentence", name: "Sentence case" },
                    Choice { id: "title", name: "Title Case" },
                ],
                default: "title",
            },
        },
        OptionInfo {
            id: NO_EMOJIS,
            name: "Remove emojis from titles",
            description: None,
            kind: Kind::Switch { default: true },
        },
        OptionInfo {
            id: THUMBNAILS,
            name: "Replace thumbnails",
            description: Some("DeArrow is told which videos it makes thumbnails for."),
            kind: Kind::Switch { default: true },
        },
        OptionInfo {
            id: FRAMES,
            name: "Use a frame from the video when nobody has picked a thumbnail",
            description: None,
            kind: Kind::Switch { default: true },
        },
    ],
};

// The first two bytes of the hash of a video's id, which many videos share. The title server learns nothing else.
type Prefix = [u8; 2];

pub struct DeArrow {
    client: Client,
    chosen: Cache<Prefix, Arc<HashMap<String, Chosen>>>,
    requests: Semaphore,
    failures: Mutex<Failures>,
}

#[derive(Default)]
struct Failures {
    in_a_row: u32,
    paused_until: Option<Instant>,
}

impl DeArrow {
    pub fn new(client: Client) -> Self {
        let chosen = Cache::builder().max_capacity(REMEMBERED_PREFIXES).time_to_live(REMEMBERED_FOR).build();
        Self { client, chosen, requests: Semaphore::new(REQUESTS_AT_ONCE), failures: Mutex::default() }
    }

    async fn fetch(&self, prefix: Prefix) -> Result<Arc<HashMap<String, Chosen>>> {
        let _permit = self.requests.acquire().await?;
        // Without this, a long list would wait for one timeout after another.
        if self.failures.lock().paused_until.is_some_and(|until| Instant::now() < until) {
            bail!("DeArrow didn't answer a moment ago");
        }
        let answer = self.ask(prefix).await;
        let mut failures = self.failures.lock();
        if answer.is_ok() {
            *failures = Failures::default();
        } else {
            failures.in_a_row += 1;
            if failures.in_a_row >= FAILURES_BEFORE_PAUSE {
                failures.paused_until = Some(Instant::now() + PAUSE);
            }
        }
        drop(failures);
        Ok(Arc::new(answer?))
    }

    async fn ask(&self, [first, second]: Prefix) -> Result<HashMap<String, Chosen>> {
        let request = self.client.get(format!("{SERVER}/{first:02x}{second:02x}"));
        let request = request.header(USER_AGENT, CLIENT_NAME).timeout(TIMEOUT);
        let response = request.send().await.context("asking DeArrow for titles")?;
        if response.status() == StatusCode::NOT_FOUND {
            return Ok(HashMap::new());
        }
        let response = response.error_for_status().context("asking DeArrow for titles")?;
        submissions::read(&response.bytes().await.context("reading DeArrow's answer")?)
    }
}

// When there's no picture yet, the service sends the browser on to `redirectUrl`.
fn thumbnail_url(video_id: &str, second: f64) -> Result<String> {
    let second = second.to_string();
    let original = format!("https://i.ytimg.com/vi/{video_id}/hqdefault.jpg");
    let query = [("videoID", video_id), ("time", &second), ("redirectUrl", &original)];
    Ok(Url::parse_with_params(THUMBNAIL_SERVER, query).context("making a thumbnail address")?.into())
}

// YouTube makes three of its own for every video. This one is from the middle.
fn frame_url(video_id: &str) -> String {
    format!("https://i.ytimg.com/vi/{video_id}/hq2.jpg")
}

fn title_format(options: &Options) -> Format {
    match options.choice(&INFO, TITLE_FORMAT) {
        "submitted" => Format::Submitted,
        "sentence" => Format::Sentence,
        _ => Format::Title,
    }
}

impl Extension for DeArrow {
    fn info(&self) -> &'static Info {
        &INFO
    }

    fn has_video(&self) -> bool {
        false
    }

    fn is_available(&self, option: &str, options: &Options) -> bool {
        match option {
            TITLE_FORMAT | NO_EMOJIS => options.is_on(&INFO, TITLES),
            FRAMES => options.is_on(&INFO, THUMBNAILS),
            _ => true,
        }
    }

    fn title(&self, original: &str, options: &Options) -> Option<String> {
        if !options.is_on(&INFO, TITLES) {
            return None;
        }
        Some(tidy(original, title_format(options), options.is_on(&INFO, NO_EMOJIS))).filter(|title| title != original)
    }

    fn branding<'a>(&'a self, video_id: &'a str, options: &'a Options) -> BoxFuture<'a, Result<Option<Branding>>> {
        async move {
            let (replaces_titles, replaces_thumbnails) =
                (options.is_on(&INFO, TITLES), options.is_on(&INFO, THUMBNAILS));
            if !replaces_titles && !replaces_thumbnails {
                return Ok(None);
            }
            let hash = Sha256::digest(video_id);
            let prefix = [hash[0], hash[1]];
            let chosen = self.chosen.try_get_with(prefix, self.fetch(prefix)).await;
            let chosen = chosen.map_err(|error| anyhow!("{error:#}"))?;
            let nothing = Chosen::default();
            let chosen = chosen.get(video_id).unwrap_or(&nothing);

            let title = chosen.title.as_ref().filter(|_| replaces_titles);
            let title = title.map(|title| format_title(title, title_format(options)));
            let second = chosen.thumbnail_at.filter(|_| replaces_thumbnails);
            let thumbnail = second.map(|second| thumbnail_url(video_id, second)).transpose()?;
            let has_frame = replaces_thumbnails && !chosen.keeps_thumbnail && options.is_on(&INFO, FRAMES);
            let frame = has_frame.then(|| frame_url(video_id));
            let branding = Branding { title, thumbnail, frame };
            Ok((branding != Branding::default()).then_some(branding))
        }
        .boxed()
    }
}
