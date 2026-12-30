use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use quick_xml::Reader;
use quick_xml::events::Event;
use reqwest::StatusCode;
use reqwest::header::CONTENT_TYPE;

use crate::api::YouTube;

const FEED: &str = "https://www.youtube.com/feeds/videos.xml";
const TIMEOUT: Duration = Duration::from_secs(15);
// They have 15 videos at most, with their descriptions.
const MAX_SIZE: usize = 1 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LastUpload {
    On(Date),
    Never,
    // The channel has no public feed, for example because it's gone.
    NoFeed,
    // Something is wrong with this one feed for now.
    NoAnswer,
}

impl YouTube {
    // From the channel's public feed, asked without saying who is signed in. An error means that YouTube
    // doesn't want more of these requests, or that there is no connection.
    pub async fn last_upload(&self, channel_id: &str) -> Result<LastUpload> {
        let request = self.client().get(FEED).query(&[("channel_id", channel_id)]).timeout(TIMEOUT);
        let mut response =
            request.send().await.map_err(reqwest::Error::without_url).context("loading a channel's feed")?;
        match response.status() {
            StatusCode::NOT_FOUND | StatusCode::GONE => return Ok(LastUpload::NoFeed),
            status if status.is_server_error() => return Ok(LastUpload::NoAnswer),
            status => ensure!(status.is_success(), "YouTube refused to send a channel's feed: {status}"),
        }
        // A bot check is a web page.
        let kind = response.headers().get(CONTENT_TYPE).and_then(|kind| kind.to_str().ok()).unwrap_or_default();
        if !kind.contains("xml") {
            bail!("YouTube sent something else than a channel's feed");
        }
        let mut feed = Vec::new();
        while let Some(part) = response.chunk().await.map_err(reqwest::Error::without_url)? {
            if feed.len() + part.len() > MAX_SIZE {
                log::warn!("a channel's feed is too long");
                return Ok(LastUpload::NoAnswer);
            }
            feed.extend_from_slice(&part);
        }
        Ok(newest(&String::from_utf8_lossy(&feed)).unwrap_or_else(|error| {
            log::warn!("a channel's feed is damaged: {error:#}");
            LastUpload::NoAnswer
        }))
    }
}

fn newest(feed: &str) -> Result<LastUpload> {
    let mut reader = Reader::from_str(feed);
    let mut newest: Option<Timestamp> = None;
    // The channel itself has a date too.
    let mut is_in_video = false;
    loop {
        match reader.read_event()? {
            Event::Start(tag) if tag.name().as_ref() == b"entry" => is_in_video = true,
            Event::Start(tag) if is_in_video && tag.name().as_ref() == b"published" => {
                let time = reader.read_text(tag.name())?;
                newest = newest.max(time.decode()?.trim().parse().ok());
            }
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(newest.map_or(LastUpload::Never, |time| LastUpload::On(time.to_zoned_datetime(TimeZone::system()).date())))
}
