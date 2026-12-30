use anyhow::{Context, Result, anyhow};
use ferristube_account::Identity;
use jiff::civil::Date;
use serde_json::{Value, json};

use crate::api::YouTube;
use crate::cards::FoundVideo;
use crate::dates::{ago, today};
use crate::edit::EditFailure;
use crate::json::{array, find, find_all, number, text};
use crate::playlist::{added_rows, first_rows, next_page, videos};

const WATCH_LATER: &str = "WL";
// Lists private and deleted videos too, which YouTube leaves out by default.
const WITH_UNAVAILABLE: &str = "wgYCCAA=";

// A page of Watch later, with what it takes to remove videos from it.
#[derive(Clone, Debug, Default)]
pub struct SavedVideos {
    pub videos: Vec<SavedVideo>,
    pub next: Option<String>,
}

#[derive(Clone, Debug)]
pub struct SavedVideo {
    pub video: FoundVideo,
    pub entry: SavedEntry,
    pub seconds: Option<u32>,
    // This day or somewhat earlier: YouTube only says "3 years ago".
    pub published: Option<Date>,
    pub is_unavailable: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedEntry {
    pub video_id: String,
    pub set_id: Option<String>,
}

impl YouTube {
    // `token` comes from `SavedVideos::next`.
    pub async fn saved_videos(&self, who: &Identity, token: Option<&str>) -> Result<SavedVideos> {
        let config = self.config_of(who).await?;
        let body = match token {
            Some(token) => json!({"continuation": token}),
            None => json!({"browseId": format!("VL{WATCH_LATER}"), "params": WITH_UNAVAILABLE}),
        };
        let response = self.web_as(&config, "browse", body).await.context("loading Watch later")?;
        let mut page = SavedVideos::default();
        if token.is_some() {
            added_rows(&response).into_iter().for_each(|rows| page.add(rows));
        } else {
            page.add(first_rows(&response)?);
        }
        Ok(page)
    }

    pub async fn remove_saved(&self, who: &Identity, entries: &[SavedEntry]) -> Result<(), EditFailure> {
        let action = |entry: &SavedEntry| match &entry.set_id {
            Some(set_id) => json!({"action": "ACTION_REMOVE_VIDEO", "setVideoId": set_id}),
            None => json!({"action": "ACTION_REMOVE_VIDEO_BY_VIDEO_ID", "removedVideoId": entry.video_id}),
        };
        self.edit_watch_later(who, entries.iter().map(action).collect()).await
    }

    // They go to the end of the list.
    pub async fn put_back_saved(&self, who: &Identity, video_ids: &[String]) -> Result<(), EditFailure> {
        let action = |id: &String| json!({"action": "ACTION_ADD_VIDEO", "addedVideoId": id});
        self.edit_watch_later(who, video_ids.iter().map(action).collect()).await
    }

    async fn edit_watch_later(&self, who: &Identity, actions: Vec<Value>) -> Result<(), EditFailure> {
        let body = json!({"playlistId": WATCH_LATER, "actions": actions});
        let response = self.edit(who, "browse/edit_playlist", body).await?;
        match response["status"].as_str() {
            Some("STATUS_SUCCEEDED") => Ok(()),
            Some(status) => Err(EditFailure::Refused(anyhow!("YouTube didn't change Watch later: {status}"))),
            None => Err(EditFailure::Unclear(anyhow!("YouTube didn't say whether it changed Watch later"))),
        }
    }
}

impl SavedVideos {
    fn add(&mut self, rows: &[Value]) {
        let today = today();
        for row in rows {
            match next_page(row) {
                Some(token) => self.next = token,
                None => self.videos.extend(videos(row).into_iter().map(|video| SavedVideo::new(video, row, today))),
            }
        }
    }
}

impl SavedVideo {
    fn new(video: FoundVideo, row: &Value, today: Date) -> Self {
        let old = &row["playlistVideoRenderer"];
        let details = video.details.as_deref().unwrap_or_default();
        let is_named_so = matches!(video.title.as_str(), "[Private video]" | "[Deleted video]" | "[Unavailable video]");
        Self {
            entry: SavedEntry { video_id: video.video_id.clone(), set_id: set_id(row) },
            seconds: number(&old["lengthSeconds"])
                .map(|seconds| seconds as u32)
                .or_else(|| seconds(video.length.as_deref()?)),
            published: details.split('•').find_map(|part| ago(part.trim(), today)),
            // A premiere that hasn't started can't be played either.
            is_unavailable: is_named_so || (old["isPlayable"] == false && old["upcomingEventData"].is_null()),
            video,
        }
    }
}

// Newer rows only have it in their menu's "Remove from Watch later".
fn set_id(row: &Value) -> Option<String> {
    if let Some(id) = text(&row["playlistVideoRenderer"]["setVideoId"]) {
        return Some(id);
    }
    let mut edits = Vec::new();
    find_all(row, "playlistEditEndpoint", &mut edits);
    let actions = edits.into_iter().filter(|edit| edit["playlistId"] == WATCH_LATER);
    let removal =
        actions.flat_map(|edit| array(&edit["actions"])).find(|action| action["action"] == "ACTION_REMOVE_VIDEO")?;
    find(removal, "setVideoId").and_then(text)
}

// Reads "1:02:03".
fn seconds(length: &str) -> Option<u32> {
    length.split(':').try_fold(0_u32, |total, part| total.checked_mul(60)?.checked_add(part.trim().parse().ok()?))
}
