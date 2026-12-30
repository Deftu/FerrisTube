mod article;
mod fact_checks;
mod link;
mod sources;

use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, bail};
use ferristube_extension::{Extension, Info, Kind, OptionInfo, Options};
use moka::future::Cache;
use parking_lot::Mutex;
use reqwest::{Client, Response};

pub use article::Article;
pub use fact_checks::{Claim, Problem, Review, explorer};
pub use sources::{Source, Sources};

const CLIENT_NAME: &str = "video-client/1.0";
const TIMEOUT: Duration = Duration::from_secs(10);
const REMEMBERED: u64 = 128;
const REMEMBERED_FOR: Duration = Duration::from_secs(60 * 60);
const LARGEST_ANSWER: usize = 1 << 20;

const LOADS_ALWAYS: &str = "load-always";
pub const KEY: &str = "fact-check-key";
pub const KEY_PAGE: &str = "https://console.cloud.google.com/apis/library/factchecktools.googleapis.com";
pub const KEY_STEPS: &str = "In Google Cloud, create a project and enable the Fact Check Tools API. Then go to Credentials, create an API key and restrict it to that API.";

pub static INFO: Info = Info {
    id: "context",
    name: "Context",
    description: "Adds a row below the description with the links a video gives, who is behind the channel, and published fact-checks about the topic. It never says whether a video is right.",
    credit: Some(("Wikipedia", "https://en.wikipedia.org")),
    license: Some(("CC BY-SA 4.0", "https://creativecommons.org/licenses/by-sa/4.0/")),
    is_on_by_default: true,
    options: &[
        OptionInfo {
            id: LOADS_ALWAYS,
            name: "Load context for every video",
            description: Some(
                "Wikidata and Wikipedia are told the channel of every video you open, and with a Google key, Google is told the title. When this is off, they are only asked once you open Context.",
            ),
            kind: Kind::Switch { default: false },
        },
        OptionInfo {
            id: KEY,
            name: "Google key for fact-checks",
            description: Some(KEY_STEPS),
            kind: Kind::Secret { link: ("Get a key", KEY_PAGE) },
        },
    ],
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Choices {
    // Asks the services before the user opens the row.
    pub loads_always: bool,
}

impl Choices {
    pub fn read(options: &Options) -> Self {
        Self { loads_always: options.is_on(&INFO, LOADS_ALWAYS) }
    }
}

pub struct VideoContext {
    client: Client,
    // Never follows a redirect, so that the user's key can't end up anywhere but at Google.
    direct: Client,
    articles: Cache<String, Option<Article>>,
    claims: Cache<String, Vec<Claim>>,
    paused_until: Mutex<Option<Instant>>,
}

impl VideoContext {
    pub fn new(client: Client, direct: Client) -> Self {
        Self { client, direct, articles: remembered(), claims: remembered(), paused_until: Mutex::default() }
    }
}

impl Extension for VideoContext {
    fn info(&self) -> &'static Info {
        &INFO
    }

    fn has_video(&self) -> bool {
        false
    }

    fn has_branding(&self) -> bool {
        false
    }
}

fn remembered<T: Clone + Send + Sync + 'static>() -> Cache<String, T> {
    Cache::builder().max_capacity(REMEMBERED).time_to_live(REMEMBERED_FOR).build()
}

async fn body(mut response: Response) -> Result<Vec<u8>> {
    let mut body = Vec::new();
    while let Some(part) = response.chunk().await.map_err(|error| error.without_url()).context("reading an answer")? {
        if body.len() + part.len() > LARGEST_ANSWER {
            bail!("the answer is too long");
        }
        body.extend_from_slice(&part);
    }
    Ok(body)
}

// One line of plain text from a service, or nothing if there is none.
fn plain(text: &str, longest: usize) -> Option<String> {
    let is_hidden = |letter: char| {
        letter.is_control()
            || matches!(letter, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
    };
    let mut line = String::new();
    let mut length = 0;
    for word in text.split(|letter: char| letter.is_whitespace() || letter.is_control()) {
        let mut letters = word.chars().filter(|letter| !is_hidden(*letter)).peekable();
        if letters.peek().is_none() {
            continue;
        }
        if !line.is_empty() {
            line.push(' ');
            length += 1;
        }
        for letter in letters {
            if length >= longest {
                line.truncate(line.trim_end().len());
                line.push('…');
                return Some(line);
            }
            line.push(letter);
            length += 1;
        }
    }
    (!line.is_empty()).then_some(line)
}
