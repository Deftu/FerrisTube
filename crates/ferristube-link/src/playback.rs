use std::ops::RangeInclusive;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::caption_id::CaptionId;
use crate::title::Title;
use crate::video_id::VideoId;

pub const MAX_QUEUE: usize = 200;
// Longer than any video, and far from where adding to a time could overflow.
const LONGEST: Duration = Duration::from_secs(30 * 24 * 60 * 60);
pub(crate) const SPEEDS: RangeInclusive<f32> = 0.1..=16.0;
pub(crate) const LOUDEST: u8 = 100;
const SAME_PLACE: Duration = Duration::from_secs(1);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Video {
    pub id: VideoId,
    #[serde(default)]
    pub is_short: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Playing,
    Paused,
    Buffering,
    // The position is the video's, which stands still meanwhile.
    Ad,
    Ended,
    // It can't be played on this device.
    Failed,
    #[serde(other)]
    Unknown,
}

impl Phase {
    // Whether the person would say that it plays.
    pub fn is_active(self) -> bool {
        matches!(self, Self::Playing | Self::Buffering | Self::Ad)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Captions {
    pub track: CaptionId,
    pub translated_to: Option<CaptionId>,
}

// It plays from the device's own disk. YouTube isn't told about that, so the others don't ask it what this is.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Download {
    // None if the others may not know it.
    pub title: Option<Title>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "Sent", into = "Sent")]
pub struct Playback {
    pub video: Video,
    pub phase: Phase,
    pub position: Duration,
    // When the position was true.
    pub at: Instant,
    // None for a live stream.
    pub length: Option<Duration>,
    pub speed: f32,
    // In percent.
    pub volume: u8,
    pub is_muted: bool,
    pub captions: Option<Captions>,
    // The height of the picture, or None for "Auto".
    pub quality: Option<u16>,
    pub download: Option<Download>,
}

impl Playback {
    pub fn position_now(&self) -> Duration {
        if self.phase != Phase::Playing {
            return self.position;
        }
        let position = self.position + self.at.elapsed().min(LONGEST).mul_f32(self.speed);
        self.length.map_or(position, |length| position.min(length))
    }

    // Whether the others can work out `now` from what they were told.
    pub fn is_expected(told: Option<&Self>, now: Option<&Self>) -> bool {
        let (Some(told), Some(now)) = (told, now) else { return told.is_none() && now.is_none() };
        let expected = Self { position: now.position, at: now.at, ..told.clone() };
        expected == *now && told.position_now().abs_diff(now.position_now()) < SAME_PLACE
    }

    pub(crate) fn is_valid(&self) -> bool {
        SPEEDS.contains(&self.speed)
            && self.volume <= LOUDEST
            && self.position <= LONGEST
            && self.length.is_none_or(|length| length <= LONGEST)
    }

    pub(crate) fn sent_before(&mut self, delay: Duration) {
        self.at = self.at.checked_sub(delay).unwrap_or(self.at);
    }
}

// Two devices' clocks can't be compared, so what crosses the link is the position at the moment of sending.
#[derive(Serialize, Deserialize)]
struct Sent {
    video: Video,
    phase: Phase,
    position_ms: u64,
    length_ms: Option<u64>,
    speed: f32,
    volume: u8,
    muted: bool,
    captions: Option<Captions>,
    quality: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    download: Option<Download>,
}

impl From<Playback> for Sent {
    fn from(it: Playback) -> Self {
        Self {
            position_ms: millis(it.position_now()),
            video: it.video,
            phase: it.phase,
            length_ms: it.length.map(millis),
            speed: it.speed,
            volume: it.volume,
            muted: it.is_muted,
            captions: it.captions,
            quality: it.quality,
            download: it.download,
        }
    }
}

impl TryFrom<Sent> for Playback {
    type Error = &'static str;

    fn try_from(it: Sent) -> Result<Self, Self::Error> {
        let playback = Self {
            video: it.video,
            phase: it.phase,
            position: Duration::from_millis(it.position_ms),
            at: Instant::now(),
            length: it.length_ms.map(Duration::from_millis),
            speed: it.speed,
            volume: it.volume,
            is_muted: it.muted,
            captions: it.captions,
            quality: it.quality,
            download: it.download,
        };
        playback.is_valid().then_some(playback).ok_or("out of range")
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Queue {
    pub videos: Vec<Video>,
    // Which of them is playing.
    pub current: Option<usize>,
    // Where it goes on while none of them plays. Behind the last one if they have all played.
    #[serde(default)]
    pub next: usize,
}

impl Queue {
    pub(crate) fn is_valid(&self) -> bool {
        self.videos.len() <= MAX_QUEUE
            && self.current.is_none_or(|current| current < self.videos.len())
            && self.next <= self.videos.len()
    }
}

pub(crate) fn is_position(position: Duration) -> bool {
    position <= LONGEST
}

pub(crate) fn millis(time: Duration) -> u64 {
    u64::try_from(time.as_millis()).unwrap_or(u64::MAX)
}
