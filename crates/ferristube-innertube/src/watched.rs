use anyhow::{Context, Result};
use ferristube_account::Identity;
use jiff::civil::Date;
use serde_json::json;

use crate::api::YouTube;
use crate::cards::Card;
use crate::dates::{heading, today};
use crate::feed::Feed;

// Which channels a page of someone's history has, newest first. Shorts don't say whose they are.
#[derive(Clone, Debug, Default)]
pub struct WatchedChannels {
    pub channels: Vec<(String, Option<Date>)>,
    // The day that the page ends in.
    pub until: Option<Date>,
    pub next: Option<String>,
}

impl YouTube {
    // `last` is the page before, if there was one.
    pub async fn watched_channels(
        &self,
        who: &Identity,
        last: Option<(&str, Option<Date>)>,
    ) -> Result<WatchedChannels> {
        let config = self.config_of(who).await?;
        let body = match last {
            Some((token, _)) => json!({"continuation": token}),
            None => json!({"browseId": "FEhistory"}),
        };
        let response = self.web_as(&config, "browse", body).await.context("loading your history")?;
        let feed = if last.is_some() { Feed::read_more(&response) } else { Feed::read(&response["contents"]) };
        Ok(WatchedChannels::read(feed, last.and_then(|(_, until)| until)))
    }
}

impl WatchedChannels {
    fn read(feed: Feed, mut day: Option<Date>) -> Self {
        let today = today();
        let mut channels = Vec::new();
        for section in feed.sections {
            // Shelves inside a day have other titles.
            day = section.title.as_deref().and_then(|title| heading(title, today)).or(day);
            for card in section.cards {
                if let Card::Video(video) = card {
                    channels.extend(video.channel_id.map(|id| (id, day)));
                }
            }
        }
        Self { channels, until: day, next: feed.next }
    }
}
