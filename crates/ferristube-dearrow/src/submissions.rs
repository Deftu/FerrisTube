use std::collections::HashMap;

use anyhow::{Context, Result};
use serde::Deserialize;
use serde_json::Value;

// What viewers chose for one video. Nothing keeps YouTube's own.
#[derive(Default)]
pub struct Chosen {
    pub title: Option<String>,
    // The second of the video to take the picture from.
    pub thumbnail_at: Option<f64>,
    // Viewers looked at YouTube's thumbnail and prefer it.
    pub keeps_thumbnail: bool,
}

#[derive(Deserialize)]
struct Submissions {
    titles: Vec<Title>,
    thumbnails: Vec<Thumbnail>,
}

#[derive(Deserialize)]
struct Title {
    title: String,
    #[serde(flatten)]
    standing: Standing,
}

#[derive(Deserialize)]
struct Thumbnail {
    timestamp: Option<f64>,
    #[serde(flatten)]
    standing: Standing,
}

#[derive(Deserialize)]
struct Standing {
    original: bool,
    votes: i64,
    locked: bool,
}

impl Standing {
    // The server puts the best submission first. One that nobody vouched for or that was voted down doesn't count.
    fn counts(&self) -> bool {
        self.locked || self.votes >= 0
    }

    // An original one means viewers prefer YouTube's.
    fn replaces_original(&self) -> bool {
        self.counts() && !self.original
    }
}

// The answer holds every video whose hash starts the same way. Most have no submissions.
pub fn read(answer: &[u8]) -> Result<HashMap<String, Chosen>> {
    let videos: HashMap<String, Value> = serde_json::from_slice(answer).context("reading DeArrow's answer")?;
    let chosen = videos.into_iter().filter_map(|(video_id, submissions)| {
        let chosen = choose(serde_json::from_value(submissions).ok()?);
        let says_something = chosen.title.is_some() || chosen.thumbnail_at.is_some() || chosen.keeps_thumbnail;
        says_something.then_some((video_id, chosen))
    });
    Ok(chosen.collect())
}

fn choose(submissions: Submissions) -> Chosen {
    let title = submissions.titles.into_iter().next().filter(|title| title.standing.replaces_original());
    let best = submissions.thumbnails.first();
    let thumbnail = best.filter(|thumbnail| thumbnail.standing.replaces_original());
    Chosen {
        title: title.map(|title| title.title).filter(|title| !title.trim().is_empty()),
        thumbnail_at: thumbnail.and_then(|thumbnail| thumbnail.timestamp).filter(|second| *second >= 0.0),
        keeps_thumbnail: best.is_some_and(|best| best.standing.counts() && best.standing.original),
    }
}
