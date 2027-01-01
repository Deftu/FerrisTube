use std::sync::Arc;

use anyhow::Result;
use ferristube_account::ProfileKey;
use ferristube_challenge::Player as Script;
use url::Url;

use crate::captions::{CaptionTrack, CaptionTracks};
use crate::config::Config;
use crate::format::{AudioFormat, Source, VideoCodec, VideoFormat};
use crate::player::{Player, Tracking};
use crate::storyboard::Storyboard;

const NO_ADDRESS: &str = "about:blank";

// A video that is on this computer.
#[derive(Clone, Debug, Default)]
pub struct OfflineVideo {
    pub video_id: String,
    pub title: String,
    pub duration: f64,
    // Reads like "1080p60". Nothing if there is only sound.
    pub quality: Option<String>,
    pub loudness_db: Option<f64>,
    pub captions: Vec<OfflineCaptions>,
    pub storyboard: Option<Storyboard>,
}

#[derive(Clone, Debug)]
pub struct OfflineCaptions {
    pub id: String,
    pub name: String,
    pub language: String,
    pub is_auto_generated: bool,
    pub is_right_to_left: bool,
}

impl OfflineVideo {
    // What `Player::videos` and `Player::audios` have for it.
    pub fn formats(&self) -> (VideoFormat, AudioFormat) {
        let label = self.quality.clone().unwrap_or_default();
        let digits = label.split(|c: char| !c.is_ascii_digit()).next().unwrap_or_default();
        let video = VideoFormat {
            quality: digits.parse().unwrap_or(0),
            is_premium: label.contains("Premium"),
            is_hdr: false,
            sphere: None,
            label,
            width: 0,
            height: 0,
            frame_rate: 0,
            codec: VideoCodec::H264,
            source: no_source(),
        };
        let audio = AudioFormat {
            bitrate: 0,
            is_opus: false,
            is_stable_volume: false,
            is_voice_boost: false,
            is_default_track: true,
            track: None,
            loudness_db: self.loudness_db,
            source: no_source(),
        };
        (video, audio)
    }
}

impl Player {
    // Without ads, and without addresses to report to, so `Reports` has nothing to send.
    pub fn offline(video: OfflineVideo) -> Result<Self> {
        let address = Url::parse(NO_ADDRESS)?;
        let (picture, sound) = video.formats();
        let tracks = video.captions.into_iter().map(|captions| CaptionTrack {
            id: captions.id,
            name: captions.name,
            language: captions.language,
            is_auto_generated: captions.is_auto_generated,
            is_translatable: false,
            is_right_to_left: captions.is_right_to_left,
            url: address.clone(),
        });
        let config = Config {
            identity: None,
            client_version: String::new(),
            visitor_data: String::new(),
            language: String::new(),
            region: String::new(),
            is_signed_in: false,
            profile: ProfileKey { index: String::new(), page: None },
        };
        Ok(Self {
            video_id: video.video_id,
            title: video.title,
            duration: video.duration,
            left_at: None,
            is_music: false,
            videos: video.quality.is_some().then_some(picture).into_iter().collect(),
            hdr_videos: Vec::new(),
            other_videos: Vec::new(),
            easy_quality: None,
            audios: vec![sound],
            audio_tracks: Vec::new(),
            captions: CaptionTracks::offline(tracks.collect()),
            storyboard: video.storyboard,
            end_screen: Vec::new(),
            watermark: None,
            paid_promotion: None,
            ads: Vec::new(),
            breaks: Vec::new(),
            answered_at: None,
            available_at: None,
            has_additions: false,
            live: None,
            user_agent: "",
            config: Arc::new(config),
            script: Script::default(),
            tracking: Tracking { playback: None, watch_time: None, first_reports: Vec::new(), report_interval: 40.0 },
        })
    }
}

fn no_source() -> Source {
    Source { url: NO_ADDRESS.to_owned(), signature: None }
}
