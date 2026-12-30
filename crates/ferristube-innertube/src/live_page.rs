use std::time::Duration;

use anyhow::{Context, Result};
use serde_json::{Value, json};

use crate::api::YouTube;
use crate::json::{array, find, number, text};
use crate::live_chat::ChatOffer;
use crate::watch::Watch;

const WAIT: f64 = 5.0;
const LONGEST_WAIT: f64 = 300.0;

// A video's page, with the chat that belongs to it.
pub struct WatchWithChat {
    pub watch: Watch,
    pub chat: Option<ChatOffer>,
    // Whether YouTube shows it before anyone asks for it.
    pub is_chat_open: bool,
}

// What changes about a live video while people watch it. Nothing for what stayed the same.
#[derive(Clone, Debug)]
pub struct LiveFacts {
    // Reads like "1,234 watching now".
    pub views: Option<String>,
    // Reads like "Started streaming 2 hours ago".
    pub date: Option<String>,
    pub title: Option<String>,
    // For the next call, and how long to wait before it. Without one, there is nothing more to ask.
    pub next: Option<String>,
    pub wait: Duration,
}

impl YouTube {
    // `params` comes from `Step::params`.
    pub async fn watch_with_chat(
        &self,
        video_id: &str,
        playlist: Option<&str>,
        params: Option<&str>,
    ) -> Result<WatchWithChat> {
        let mut body = self.about_video(video_id);
        for (name, value) in [("playlistId", playlist), ("params", params)] {
            if let Some(value) = value {
                body[name] = json!(value);
            }
        }
        let response = self.web("next", body).await.context("loading the video's page")?;
        let bar = &response["contents"]["twoColumnWatchNextResults"]["conversationBar"];
        let state = bar["liveChatRenderer"]["initialDisplayState"].as_str().unwrap_or_default();
        Ok(WatchWithChat {
            watch: Watch::read(&response),
            chat: ChatOffer::read(&response),
            is_chat_open: !state.ends_with("COLLAPSED"),
        })
    }

    // `token` comes from `LiveFacts::next`.
    pub async fn live_facts(&self, video_id: &str, token: Option<&str>) -> Result<LiveFacts> {
        let body = match token {
            Some(token) => json!({"continuation": token}),
            None => json!({"videoId": video_id}),
        };
        let response = self.web("updated_metadata", body).await.context("asking how many people watch")?;
        Ok(LiveFacts::read(&response))
    }
}

impl LiveFacts {
    fn read(response: &Value) -> Self {
        let action =
            |name: &str| array(&response["actions"]).iter().map(|action| &action[name]).find(|it| !it.is_null());
        let views = action("updateViewershipAction").and_then(|action| find(action, "videoViewCountRenderer"));
        let next = &response["continuation"]["timedContinuationData"];
        let wait = number(&next["timeoutMs"]).map_or(WAIT, |wait| wait / 1000.0);
        Self {
            views: views.and_then(|views| text(&views["viewCount"])),
            date: action("updateDateTextAction").and_then(|action| text(&action["dateText"])),
            title: action("updateTitleAction").and_then(|action| text(&action["title"])),
            next: next["continuation"].as_str().map(str::to_owned),
            wait: Duration::from_secs_f64(wait.clamp(WAIT, LONGEST_WAIT)),
        }
    }
}
