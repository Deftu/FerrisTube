use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};

use crate::api::YouTube;
use crate::json::{find, find_all, number, text};

// A part of a video that someone cut out to share.
#[derive(Clone, Debug, PartialEq)]
pub struct Clip {
    pub video_id: String,
    // In seconds.
    pub start: f64,
    pub end: f64,
}

pub fn clip_url(id: &str) -> String {
    format!("https://www.youtube.com/clip/{id}")
}

impl YouTube {
    pub async fn clip(&self, id: &str) -> Result<Clip> {
        let answer = self.web("navigation/resolve_url", json!({"url": clip_url(id)})).await;
        let answer = answer.context("looking for a clip")?;
        let endpoint = find(&answer["endpoint"], "watchEndpoint").context("the link doesn't lead to a video")?;
        let video_id = text(&endpoint["videoId"]).context("the clip has no video")?;
        if let Some((start, end)) = part(endpoint) {
            return Ok(Clip { video_id, start, end });
        }
        let mut body = json!({"videoId": video_id});
        if let Some(params) = endpoint["params"].as_str() {
            body["params"] = json!(params);
        }
        let page = self.web("next", body).await.context("loading a clip")?;
        let (start, end) = part(&page["engagementPanels"]).context("YouTube didn't say which part the clip is")?;
        ensure!(end > start, "the clip ends before it starts");
        Ok(Clip { video_id, start, end })
    }
}

// The page tells its player to repeat it.
fn part(page: &Value) -> Option<(f64, f64)> {
    let mut found = Vec::new();
    ["loopCommand", "clipConfig"].iter().for_each(|name| find_all(page, name, &mut found));
    found.into_iter().find_map(|part| {
        let seconds = |name: &str| number(&part[name]).filter(|time| time.is_finite()).map(|time| time / 1000.0);
        Some((seconds("startTimeMs")?.max(0.0), seconds("endTimeMs")?))
    })
}
