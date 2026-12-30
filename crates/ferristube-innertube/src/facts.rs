use anyhow::{Context, Result};
use serde_json::Value;

use crate::api::YouTube;
use crate::json::{array, number, text};
use crate::link::{PageLink, page_link};

// What the website's player knows about a video and the page doesn't show. Any of it can be missing.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct VideoFacts {
    // Reads like "2009-10-24T23:57:33-07:00", or only the day.
    pub published: Option<String>,
    // In the website's language.
    pub category: Option<String>,
    pub keywords: Vec<String>,
    pub views: Option<u64>,
    pub likes: Option<u64>,
    pub is_age_limited: Option<bool>,
    // Reads like "@name".
    pub handle: Option<String>,
    // For a stream or a premiere that is over.
    pub broadcast: Option<Broadcast>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Broadcast {
    pub is_premiere: bool,
    // Both read like "2009-10-24T23:57:33+00:00".
    pub started: Option<String>,
    pub ended: Option<String>,
}

impl YouTube {
    pub async fn video_facts(&self, video_id: &str) -> Result<VideoFacts> {
        let body = self.about_video(video_id);
        let response = self.web("player", body).await.context("asking what kind of video this is")?;
        Ok(VideoFacts::read(&response))
    }
}

impl VideoFacts {
    fn read(response: &Value) -> Self {
        let (details, page) = (&response["videoDetails"], &response["microformat"]["playerMicroformatRenderer"]);
        let count = |value: &Value| number(value).filter(|count| *count >= 0.0 && count.is_finite());
        let is_live_content = details["isLiveContent"] == true;
        let broadcast = &page["liveBroadcastDetails"];
        let handle = text(&page["ownerProfileUrl"]).and_then(|url| match page_link(&url) {
            Some(PageLink::Channel(name)) if name.starts_with('@') => Some(name),
            _ => None,
        });
        Self {
            published: text(&page["publishDate"]).or_else(|| text(&page["uploadDate"])),
            category: text(&page["category"]).filter(|category| !category.is_empty()),
            keywords: array(&details["keywords"]).iter().filter_map(text).collect(),
            views: count(&page["viewCount"]).or_else(|| count(&details["viewCount"])).map(|count| count as u64),
            likes: count(&page["likeCount"]).map(|count| count as u64),
            is_age_limited: page["isFamilySafe"].as_bool().map(|is_safe| !is_safe),
            handle,
            broadcast: (is_live_content || broadcast.is_object()).then(|| Broadcast {
                is_premiere: !is_live_content,
                started: text(&broadcast["startTimestamp"]),
                ended: text(&broadcast["endTimestamp"]),
            }),
        }
    }
}
