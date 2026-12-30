use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use m3u8_rs::{ByteRange, KeyMethod, MediaPlaylist, MediaSegment};
use reqwest::header::{RANGE, USER_AGENT};
use reqwest::{Client, Response, StatusCode, Url};
use tokio::time::timeout;

use crate::fetch::{Location, StreamRefused};
use crate::live::numbered::body;
use crate::live::source::Fetched;
use crate::live::timeline::Timeline;

const ANSWER_TIMEOUT: Duration = Duration::from_secs(20);

// The segments that an HLS media playlist names. Reading it again gives the new ones.
#[derive(Default)]
pub struct Playlist {
    base: Option<Url>,
    list: Option<MediaPlaylist>,
    header: Option<(Url, Arc<[u8]>)>,
}

impl Playlist {
    pub async fn refresh(&mut self, client: &Client, location: &Location, timeline: &Timeline) -> Result<()> {
        let url = Url::parse(&location.url).context("YouTube sent a damaged playlist address")?;
        let mut response = get(client, location, url, None).await?;
        check(&response)?;
        let base = response.url().clone();
        let text = body(&mut response).await?;
        let list = m3u8_rs::parse_media_playlist_res(&text).ok().context("YouTube sent a damaged playlist")?;
        let is_protected =
            |segment: &MediaSegment| segment.key.as_ref().is_some_and(|key| !matches!(key.method, KeyMethod::None));
        ensure!(!list.segments.iter().any(is_protected), "this live stream is protected");
        let count = list.segments.len() as u64;
        if count > 0 {
            let last = list.media_sequence + count - 1;
            if let Some(before) = list.media_sequence.checked_sub(1) {
                timeline.note_gone(before);
            }
            let length: f64 = list.segments.iter().map(|segment| f64::from(segment.duration)).sum();
            timeline.note_length(length / count as f64);
            timeline.note_head(last, None);
            if list.end_list {
                timeline.finish(Some(last));
            }
        }
        (self.base, self.list) = (Some(base), Some(list));
        Ok(())
    }

    pub async fn fetch(
        &mut self,
        client: &Client,
        location: &Location,
        number: u64,
        timeline: &Timeline,
    ) -> Result<Fetched> {
        if self.segment(number).is_none() {
            self.refresh(client, location, timeline).await?;
        }
        let Some((base, segment)) = self.base.clone().zip(self.segment(number).cloned()) else {
            return Ok(Fetched::Missing);
        };
        let mut data = Vec::new();
        if let Some(map) = &segment.map {
            let url = base.join(&map.uri).context("reading the playlist")?;
            let header = match &self.header {
                Some((known, header)) if *known == url => header.clone(),
                _ => {
                    let mut response = get(client, location, url.clone(), map.byte_range.as_ref()).await?;
                    check(&response)?;
                    let header: Arc<[u8]> = body(&mut response).await?.into();
                    self.header = Some((url, header.clone()));
                    header
                }
            };
            data.extend_from_slice(&header);
        }
        let url = base.join(&segment.uri).context("reading the playlist")?;
        let mut response = get(client, location, url, segment.byte_range.as_ref()).await?;
        if matches!(response.status(), StatusCode::NOT_FOUND | StatusCode::GONE) {
            return Ok(Fetched::Missing);
        }
        check(&response)?;
        data.append(&mut body(&mut response).await?);
        Ok(Fetched::Data(data))
    }

    fn segment(&self, number: u64) -> Option<&MediaSegment> {
        let list = self.list.as_ref()?;
        list.segments.get(usize::try_from(number.checked_sub(list.media_sequence)?).ok()?)
    }
}

async fn get(client: &Client, location: &Location, url: Url, range: Option<&ByteRange>) -> Result<Response> {
    let mut request = client.get(url).header(USER_AGENT, location.user_agent);
    if let Some(range) = range {
        let Some(from) = range.offset else { bail!("the playlist doesn't say where its segment is") };
        let to = from.saturating_add(range.length).saturating_sub(1);
        request = request.header(RANGE, format!("bytes={from}-{to}"));
    }
    let response = timeout(ANSWER_TIMEOUT, request.send()).await.context("the server didn't answer")?;
    Ok(response.map_err(reqwest::Error::without_url)?)
}

fn check(response: &Response) -> Result<()> {
    if response.status().is_client_error() {
        return Err(StreamRefused(response.status()).into());
    }
    response.error_for_status_ref().map_err(reqwest::Error::without_url)?;
    Ok(())
}
