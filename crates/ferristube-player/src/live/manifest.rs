use std::collections::HashSet;
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use m3u8_rs::AlternativeMediaType;
use reqwest::header::USER_AGENT;
use reqwest::{Client, Url};
use tokio::time::timeout;

use crate::fetch::{Location, StreamRefused};
use crate::live::LiveAddress;
use crate::live::numbered::body;

const ANSWER_TIMEOUT: Duration = Duration::from_secs(20);

// What an HLS stream offers, for when YouTube sends nothing else.
#[derive(Clone)]
pub struct Manifest {
    // The best one first.
    pub videos: Vec<ManifestVideo>,
    pub audios: Vec<ManifestAudio>,
}

#[derive(Clone)]
pub struct ManifestVideo {
    pub width: u32,
    pub height: u32,
    pub frame_rate: u32,
    pub bitrate: u64,
    pub codecs: String,
    pub address: LiveAddress,
    // A `ManifestAudio::group`.
    pub audio: String,
}

#[derive(Clone)]
pub struct ManifestAudio {
    pub group: String,
    pub name: String,
    pub language: Option<String>,
    pub is_default: bool,
    pub address: LiveAddress,
}

impl Manifest {
    pub async fn fetch(client: &Client, location: &Location) -> Result<Self> {
        let request = client.get(&location.url).header(USER_AGENT, location.user_agent).send();
        let response = timeout(ANSWER_TIMEOUT, request).await.context("the server didn't answer")?;
        let mut response = response.map_err(reqwest::Error::without_url)?;
        if response.status().is_client_error() {
            return Err(StreamRefused(response.status()).into());
        }
        response.error_for_status_ref().map_err(reqwest::Error::without_url)?;
        let base = response.url().clone();
        let text = body(&mut response).await?;
        Self::read(&text, &base, location.user_agent)
    }

    fn read(text: &[u8], base: &Url, user_agent: &'static str) -> Result<Self> {
        let list = m3u8_rs::parse_master_playlist_res(text).ok().context("YouTube sent a damaged live manifest")?;
        let address = |uri: &str| {
            let url = base.join(uri).ok()?.into();
            Some(LiveAddress::Playlist(Location { url, user_agent, available_at: None }))
        };
        let audios: Vec<_> = list
            .alternatives
            .into_iter()
            .filter(|media| media.media_type == AlternativeMediaType::Audio)
            .filter_map(|media| {
                Some(ManifestAudio {
                    address: address(media.uri.as_deref()?)?,
                    group: media.group_id,
                    name: media.name,
                    language: media.language,
                    is_default: media.default,
                })
            })
            .collect();
        let mut videos: Vec<_> = list
            .variants
            .into_iter()
            .filter(|variant| !variant.is_i_frame)
            .filter_map(|variant| {
                let size = variant.resolution?;
                Some(ManifestVideo {
                    width: size.width as u32,
                    height: size.height as u32,
                    frame_rate: variant.frame_rate.unwrap_or(30.0).round() as u32,
                    bitrate: variant.average_bandwidth.unwrap_or(variant.bandwidth),
                    codecs: variant.codecs.unwrap_or_default(),
                    address: address(&variant.uri)?,
                    audio: variant.audio.filter(|group| audios.iter().any(|audio| audio.group == *group))?,
                })
            })
            .collect();
        ensure!(!videos.is_empty(), "YouTube didn't send a playable stream for this video");
        // The same picture comes once per sound quality. The richest one has the best sound.
        videos.sort_by_key(|video| (u64::from(video.width) * u64::from(video.height), video.frame_rate, video.bitrate));
        videos.reverse();
        let mut seen = HashSet::new();
        videos.retain(|video| {
            let key = (video.width, video.height, video.frame_rate, video.codecs.get(..4).map(str::to_owned));
            seen.insert(key)
        });
        Ok(Self { videos, audios })
    }
}
