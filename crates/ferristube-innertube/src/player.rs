use std::fmt;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ferristube_challenge::Player as Script;
use serde_json::Value;

use crate::ad_breaks::{self, PlannedBreak};
use crate::ads::{self, Ad};
use crate::audio_track::AudioTrack;
use crate::captions::CaptionTracks;
use crate::config::Config;
use crate::consent::Warning;
use crate::end_screen::EndElement;
use crate::format::{self, AudioFormat, Av1, VideoFormat, Videos};
use crate::json::{array, number, text};
use crate::live::{Live, LiveState};
use crate::overlays::{PaidPromotion, Watermark};
use crate::storyboard::Storyboard;

// The largest quality that counts as SD.
const SD: u32 = 480;

#[derive(Clone, Debug)]
pub struct Player {
    pub video_id: String,
    pub title: String,
    pub duration: f64,
    // How far the account watched it, on any device.
    pub left_at: Option<f64>,
    pub videos: Vec<VideoFormat>,
    // Whoever plays these has to show HDR, or to fit it into SDR.
    pub hdr_videos: Vec<VideoFormat>,
    // Qualities of `videos` once more, in AV1.
    pub(crate) av1_videos: Vec<VideoFormat>,
    pub audios: Vec<AudioFormat>,
    // Empty if there is only one language.
    pub audio_tracks: Vec<AudioTrack>,
    pub captions: CaptionTracks,
    pub storyboard: Option<Storyboard>,
    pub end_screen: Vec<EndElement>,
    pub watermark: Option<Watermark>,
    pub paid_promotion: Option<PaidPromotion>,
    // The ones before the video.
    pub ads: Vec<Ad>,
    pub breaks: Vec<PlannedBreak>,
    // Nothing for a download.
    pub answered_at: Option<Instant>,
    pub available_at: Option<Instant>,
    // Nothing for a normal video.
    pub live: Option<Live>,
    pub(crate) user_agent: &'static str,
    // Who asked for the video, and so who watches it.
    pub(crate) config: Arc<Config>,
    // The streams' challenges only work with the script they were made for.
    pub(crate) script: Script,
    pub(crate) tracking: Tracking,
}

#[derive(Clone, Debug)]
pub(crate) struct Tracking {
    pub playback: Option<String>,
    pub watch_time: Option<String>,
    pub first_reports: Vec<f64>,
    pub report_interval: f64,
}

#[derive(Clone, Debug)]
pub struct Refused {
    pub status: String,
    pub reason: String,
    // Set if the video plays once the person agrees, see `YouTube::agree_to_warning`.
    pub warning: Option<Warning>,
    // Only its English text tells it apart, so in another language it's every refusal that could be one.
    is_bot_check: bool,
}

impl Refused {
    // A bot check, an age check or a private video.
    pub fn needs_sign_in(&self) -> bool {
        self.status == "LOGIN_REQUIRED"
    }

    // A stream or premiere that hasn't started, or one that ended without a recording.
    pub fn is_offline(&self) -> bool {
        self.status == "LIVE_STREAM_OFFLINE"
    }

    pub fn is_bot_check(&self) -> bool {
        self.is_bot_check
    }
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.reason)
    }
}

impl std::error::Error for Refused {}

impl Player {
    pub(crate) fn read(
        response: &Value,
        user_agent: &'static str,
        config: Arc<Config>,
        script: Script,
    ) -> Result<Self, Refused> {
        let playability = &response["playabilityStatus"];
        let refuse = |status: &str, reason: String| {
            Err(Refused { status: status.to_owned(), reason, warning: None, is_bot_check: false })
        };
        let status = playability["status"].as_str().unwrap_or("ERROR");
        if status != "OK" {
            let warning = Warning::read(playability);
            let shown = &playability["errorScreen"]["playerErrorMessageRenderer"]["reason"];
            let shown = warning.as_ref().and_then(|_| text(shown)).filter(|text| !text.trim().is_empty());
            let reason = shown.or_else(|| text(&playability["reason"]));
            let reason = reason.unwrap_or_else(|| "This video is unavailable".into());
            let is_age_check = !playability["desktopLegacyAgeGateReason"].is_null();
            let is_readable = config.language.starts_with("en");
            let is_bot_check = status == "LOGIN_REQUIRED"
                && !is_age_check
                && (!is_readable || reason.to_ascii_lowercase().contains("not a bot"));
            return Err(Refused { status: status.to_owned(), reason, warning, is_bot_check });
        }
        let details = &response["videoDetails"];
        let live = Live::read(response);
        let Videos { regular: videos, hdr: hdr_videos, av1: av1_videos } = format::videos(&response["streamingData"]);
        let audios = format::audios(response);
        let has_manifest = live.as_ref().is_some_and(Live::has_manifest);
        if (videos.is_empty() || audios.is_empty()) && !has_manifest {
            return refuse("NO_STREAMS", "YouTube didn't send a playable stream for this video".into());
        }
        let ads = ads::before_video(response, user_agent, &config);
        let duration = number(&details["lengthSeconds"]).unwrap_or(0.0);
        let wait: f64 = ads.iter().map(Ad::shortest_time).sum();
        Ok(Self {
            video_id: details["videoId"].as_str().unwrap_or_default().to_owned(),
            title: details["title"].as_str().unwrap_or_default().to_owned(),
            duration,
            left_at: number(&response["playerConfig"]["playbackStartConfig"]["startSeconds"]),
            audio_tracks: AudioTrack::read_all(&response["streamingData"], &audios),
            captions: CaptionTracks::read(&response["captions"]),
            storyboard: Storyboard::read(&response["storyboards"], duration),
            end_screen: EndElement::read_all(&response["endscreen"]),
            watermark: Watermark::read(response),
            paid_promotion: PaidPromotion::read(response),
            breaks: ad_breaks::read(response, duration, user_agent, &config),
            videos,
            hdr_videos,
            av1_videos,
            audios,
            answered_at: Some(Instant::now()),
            available_at: (wait > 0.0).then(|| Instant::now() + Duration::from_secs_f64(wait.min(600.0))),
            ads,
            live,
            user_agent,
            config,
            script,
            tracking: Tracking::read(&response["playbackTracking"]),
        })
    }
}

impl Player {
    pub fn is_live(&self) -> bool {
        self.live.as_ref().is_some_and(|live| live.state == LiveState::Now)
    }

    // The other codec is as good, but smaller, and more work for a computer that can't decode it in hardware.
    pub fn prefer_av1(&mut self, choice: Av1) {
        let rows = match choice {
            Av1::Auto => return,
            Av1::Sd => SD,
            Av1::Always => u32::MAX,
        };
        for video in self.videos.iter_mut().filter(|video| video.quality <= rows) {
            if let Some(av1) = self.av1_videos.iter().find(|av1| av1.label == video.label) {
                *video = av1.clone();
            }
        }
    }

    // For whoever needs a video with an end, like a download.
    pub fn finished(self) -> Result<Self, Refused> {
        match &self.live {
            Some(_) => Err(Refused {
                status: "LIVE".into(),
                reason: "This video is a live stream".into(),
                warning: None,
                is_bot_check: false,
            }),
            None => Ok(self),
        }
    }
}

impl Tracking {
    fn read(tracking: &Value) -> Self {
        let url = |key: &str| tracking[key]["baseUrl"].as_str().map(str::to_owned);
        Self {
            playback: url("videostatsPlaybackUrl"),
            watch_time: url("videostatsWatchtimeUrl"),
            first_reports: array(&tracking["videostatsScheduledFlushWalltimeSeconds"])
                .iter()
                .filter_map(number)
                .collect(),
            report_interval: number(&tracking["videostatsDefaultFlushIntervalSeconds"])
                .filter(|&s| s > 0.0)
                .unwrap_or(40.0),
        }
    }
}
