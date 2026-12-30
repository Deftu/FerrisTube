mod categories;
mod segments;
mod submission;

use std::ops::Range;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, anyhow};
use ferristube_extension::{Extension, Info, Options, Segment, VideoExtras};
use futures::FutureExt;
use futures::future::BoxFuture;
use moka::future::Cache;
use reqwest::header::USER_AGENT;
use reqwest::{Client, StatusCode};
use serde_json::to_string;
use sha2::{Digest, Sha256};

use crate::categories::{CATEGORIES, OPTIONS, action};
use crate::segments::segments;
use crate::submission::Submission;

const SERVER: &str = "https://sponsor.ajay.app/api/skipSegments";
const CLIENT_NAME: &str = "video-client/1.0";
const TIMEOUT: Duration = Duration::from_secs(5);
const REMEMBERED_VIDEOS: u64 = 64;
const REMEMBERED_FOR: Duration = Duration::from_secs(15 * 60);

pub static INFO: Info = Info {
    id: "sponsorblock",
    name: "SponsorBlock",
    description: "Skips sponsors and other segments that viewers have marked.",
    credit: Some(("SponsorBlock", "https://sponsor.ajay.app")),
    license: Some(("CC BY-NC-SA 4.0", "https://creativecommons.org/licenses/by-nc-sa/4.0/")),
    is_on_by_default: false,
    options: &OPTIONS,
};

pub struct SponsorBlock {
    client: Client,
    submissions: Cache<String, Arc<[Submission]>>,
}

impl SponsorBlock {
    pub fn new(client: Client) -> Self {
        let submissions = Cache::builder().max_capacity(REMEMBERED_VIDEOS).time_to_live(REMEMBERED_FOR).build();
        Self { client, submissions }
    }

    // Every category is asked for, so changing an option doesn't need a new request.
    async fn fetch(&self, video_id: &str) -> Result<Arc<[Submission]>> {
        let hash = Sha256::digest(video_id);
        let categories = CATEGORIES.each_ref().map(|category| category.id);
        let response = self
            .client
            .get(format!("{SERVER}/{:02x}{:02x}", hash[0], hash[1]))
            .query(&[("categories", to_string(&categories)?.as_str()), ("actionTypes", r#"["skip"]"#)])
            .header(USER_AGENT, CLIENT_NAME)
            .timeout(TIMEOUT)
            .send()
            .await
            .context("asking SponsorBlock for segments")?;
        if response.status() == StatusCode::NOT_FOUND {
            return Ok(Arc::default());
        }
        let response = response.error_for_status().context("asking SponsorBlock for segments")?;
        let answer = response.bytes().await.context("reading SponsorBlock's answer")?;
        Ok(submission::read(&answer, video_id)?.into())
    }
}

impl Extension for SponsorBlock {
    fn info(&self) -> &'static Info {
        &INFO
    }

    fn has_branding(&self) -> bool {
        false
    }

    fn saved_segment(&self, id: &str, name: &str, range: Range<f64>, options: &Options) -> Option<Segment> {
        let category = CATEGORIES.iter().find(|category| category.short_name == name)?;
        let action = action(options, category)?;
        Some(Segment { id: id.to_owned(), range, name: category.short_name, colour: category.colour, action })
    }

    fn video<'a>(
        &'a self,
        video_id: &'a str,
        length: Option<f64>,
        options: &'a Options,
    ) -> BoxFuture<'a, Result<VideoExtras>> {
        async move {
            if CATEGORIES.iter().all(|category| action(options, category).is_none()) {
                return Ok(VideoExtras::default());
            }
            let submissions = self.submissions.try_get_with_by_ref(video_id, self.fetch(video_id)).await;
            let submissions = submissions.map_err(|error| anyhow!("{error:#}"))?;
            Ok(VideoExtras { segments: segments(&submissions, length, options), ..VideoExtras::default() })
        }
        .boxed()
    }
}
