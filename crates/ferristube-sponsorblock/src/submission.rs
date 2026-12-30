use std::ops::Range;

use anyhow::{Context, Result};
use serde::Deserialize;
use serde_json::Value;

use crate::categories::{CATEGORIES, Category};

// A part of a video as somebody marked it.
pub struct Submission {
    pub id: String,
    pub category: &'static Category,
    pub range: Range<f64>,
    // How long the video was at the time. Not always known.
    pub video_length: Option<f64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Video {
    #[serde(rename = "videoID")]
    id: String,
    segments: Vec<Value>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Marked {
    #[serde(rename = "UUID")]
    id: String,
    category: String,
    action_type: String,
    segment: [f64; 2],
    #[serde(default)]
    video_duration: Option<f64>,
}

// The answer holds every video whose hash starts the same way.
pub fn read(answer: &[u8], video_id: &str) -> Result<Vec<Submission>> {
    let videos: Vec<Video> = serde_json::from_slice(answer).context("reading SponsorBlock's answer")?;
    let marked = videos.into_iter().filter(|video| video.id == video_id).flat_map(|video| video.segments);
    let mut submissions: Vec<_> = marked.filter_map(submission).collect();
    submissions.sort_by(|a, b| a.range.start.total_cmp(&b.range.start));
    Ok(submissions)
}

fn submission(marked: Value) -> Option<Submission> {
    let marked: Marked = serde_json::from_value(marked).ok()?;
    let category = CATEGORIES.iter().find(|category| category.id == marked.category)?;
    let [start, end] = marked.segment;
    let is_usable = marked.action_type == "skip" && start >= 0.0 && end > start;
    let video_length = marked.video_duration.filter(|length| *length > 0.0);
    is_usable.then_some(Submission { id: marked.id, category, range: start..end, video_length })
}
