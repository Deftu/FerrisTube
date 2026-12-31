use anyhow::{Context, Result, ensure};
use serde_json::Value;

use crate::api::YouTube;
use crate::cards::FoundVideo;
use crate::config::Config;
use crate::consent::Warning;
use crate::json::{image, number, text};
use crate::watch::Watch;

// A video that was looked up by its ID.
pub struct KnownVideo {
    pub video: FoundVideo,
    pub audience: Audience,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Audience {
    Everyone,
    // Whoever has the link.
    Unlisted,
    Private,
    // YouTube didn't say.
    Unknown,
}

impl YouTube {
    // What a list shows about a video of which only the ID is known.
    pub async fn video_card(&self, video_id: &str) -> Result<KnownVideo> {
        self.look_up_video(&*self.config().await?, video_id).await
    }

    // For a video that somebody else may be watching. The account isn't told about it.
    pub async fn video_card_signed_out(&self, video_id: &str) -> Result<KnownVideo> {
        self.look_up_video(&*self.guest_config().await?, video_id).await
    }

    async fn look_up_video(&self, config: &Config, video_id: &str) -> Result<KnownVideo> {
        let response =
            self.web_as(config, "player", self.about_video(video_id)).await.context("loading a video's title")?;
        let details = &response["videoDetails"];
        let Some(video) = FoundVideo::read_details(details) else {
            ensure!(Warning::read(&response["playabilityStatus"]).is_some(), "YouTube sent no title");
            return self.look_up_page(config, video_id).await;
        };
        ensure!(video.video_id == video_id, "YouTube sent another video");
        let is_unlisted = response["microformat"]["playerMicroformatRenderer"]["isUnlisted"].as_bool();
        let audience = match (details["isPrivate"].as_bool(), is_unlisted) {
            (Some(true), _) => Audience::Private,
            (Some(false), Some(true)) => Audience::Unlisted,
            (Some(false), Some(false)) => Audience::Everyone,
            _ => Audience::Unknown,
        };
        Ok(KnownVideo { video, audience })
    }

    // Before somebody has agreed to a video's warning, its title may only be on its page.
    async fn look_up_page(&self, config: &Config, video_id: &str) -> Result<KnownVideo> {
        let response =
            self.web_as(config, "next", self.about_video(video_id)).await.context("loading a video's title")?;
        let page = Watch::read(&response);
        ensure!(!page.title.is_empty(), "YouTube sent no title");
        let known = |text: String| Some(text).filter(|text| !text.is_empty());
        let video = FoundVideo {
            video_id: video_id.to_owned(),
            title: page.title,
            channel: known(page.channel.name),
            channel_id: known(page.channel.id),
            thumbnail: Some(format!("https://i.ytimg.com/vi/{video_id}/mqdefault.jpg")),
            ..FoundVideo::default()
        };
        Ok(KnownVideo { video, audience: Audience::Unknown })
    }
}

impl FoundVideo {
    fn read_details(details: &Value) -> Option<Self> {
        let is_live = details["isLive"] == true;
        let length = number(&details["lengthSeconds"]).filter(|&seconds| seconds > 0.0).map(length);
        Some(Self {
            video_id: text(&details["videoId"])?,
            title: text(&details["title"])?,
            channel: text(&details["author"]),
            channel_id: text(&details["channelId"]),
            length: if is_live { Some("LIVE".into()) } else { length },
            is_live,
            thumbnail: image(&details["thumbnail"], 336),
            ..Self::default()
        })
    }
}

fn length(seconds: f64) -> String {
    let seconds = seconds as u64;
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 { format!("{hours}:{minutes:02}:{seconds:02}") } else { format!("{minutes}:{seconds:02}") }
}
