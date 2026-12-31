use std::time::{Duration, Instant};

use ferristube_link::{CaptionId, Captions, MAX_QUEUE, Phase, Playback, Queue, Video, VideoId};
use serde_json::{Value, from_str};

use crate::command::Start;
use crate::message::Message;

const LONGEST: f64 = 30.0 * 24.0 * 60.0 * 60.0;
const SPEEDS: (f64, f64) = (0.1, 16.0);
// So close to the end, a video that stopped is over.
const END: f64 = 2.0;
const AD: i64 = 1081;

// What is known about the TV from its messages.
pub struct State {
    video: Option<VideoId>,
    phase: Phase,
    position: Duration,
    at: Instant,
    length: Option<Duration>,
    speed: f32,
    volume: Option<u8>,
    is_muted: bool,
    captions: Option<CaptionId>,
    queue: Vec<VideoId>,
    index: Option<usize>,
    has_ad: bool,
    can_skip_ad: bool,
    // Whether YouTube is open there. Nothing until YouTube says it.
    pub has_screen: Option<bool>,
    pub is_closed: bool,
    // Whether it has said what it plays, over the connection that there is now.
    pub has_answered: bool,
}

impl State {
    pub fn new() -> Self {
        Self {
            video: None,
            phase: Phase::Buffering,
            position: Duration::ZERO,
            at: Instant::now(),
            length: None,
            speed: 1.0,
            volume: None,
            is_muted: false,
            captions: None,
            queue: Vec::new(),
            index: None,
            has_ad: false,
            can_skip_ad: false,
            has_screen: None,
            is_closed: false,
            has_answered: false,
        }
    }

    // Until the TV says itself what it does.
    pub fn expect(&mut self, start: &Start) {
        self.change_video(Some(start.video));
        self.phase = Phase::Buffering;
        self.position = start.position;
        self.at = Instant::now();
    }

    pub fn is_playing(&self, video: VideoId) -> bool {
        self.video == Some(video) && self.phase == Phase::Playing && !self.has_ad
    }

    pub fn has_volume(&self) -> bool {
        self.volume.is_some()
    }

    pub fn can_skip_ad(&self) -> bool {
        self.has_ad && self.can_skip_ad
    }

    fn change_video(&mut self, video: Option<VideoId>) {
        if self.video != video {
            self.video = video;
            self.length = None;
            self.position = Duration::ZERO;
            self.at = Instant::now();
            self.captions = None;
            self.has_ad = false;
            self.can_skip_ad = false;
        }
    }

    pub fn hear(&mut self, message: &Message) {
        match message.name.as_str() {
            "nowPlaying" => {
                self.has_answered = true;
                self.change_video(message.text("videoId").and_then(VideoId::new));
                self.index = message.number("currentIndex").and_then(place);
                self.follow(message);
            }
            "onStateChange" => {
                self.has_answered = true;
                self.follow(message);
            }
            "adPlaying" | "onAdStateChange" => {
                // Playing, paused or loading. Everything else is after it.
                self.has_ad = matches!(whole(message.number("adState")), Some(1..=3 | AD));
                self.can_skip_ad = message.flag("isSkipEnabled").unwrap_or(false);
            }
            "onVolumeChanged" => {
                if let Some(volume) = message.number("volume") {
                    self.volume = Some(volume.clamp(0.0, 100.0).round() as u8);
                }
                self.is_muted = message.flag("muted").unwrap_or(self.is_muted);
            }
            "onPlaybackSpeedChanged" => {
                if let Some(speed) = message.number("playbackSpeed") {
                    // From here on it's another speed.
                    self.position = self.now();
                    self.at = Instant::now();
                    self.speed = speed.clamp(SPEEDS.0, SPEEDS.1) as f32;
                }
            }
            "onSubtitlesTrackChanged" => {
                self.captions = message.text("vss_id").and_then(CaptionId::new);
            }
            "playlistModified" => {
                let videos = message.text("videoIds").unwrap_or_default().split(',');
                self.queue = videos.filter_map(VideoId::new).take(MAX_QUEUE).collect();
                self.index = message.number("currentIndex").and_then(place);
            }
            "loungeStatus" => {
                let devices = message.text("devices").and_then(|devices| from_str::<Vec<Value>>(devices).ok());
                self.has_screen = devices.map(|all| all.iter().any(|device| device["type"] == "LOUNGE_SCREEN"));
            }
            "loungeScreenDisconnected" => self.is_closed = true,
            _ => {}
        }
    }

    fn follow(&mut self, message: &Message) {
        let state = whole(message.number("state"));
        self.has_ad = state == Some(AD) || (self.has_ad && state.is_none());
        if self.has_ad {
            // The time is the ad's then.
            return;
        }
        if let Some(length) = message.number("duration") {
            self.length = (length > 0.0).then(|| time(length));
        }
        if let Some(position) = message.number("currentTime") {
            self.position = time(position);
            self.at = Instant::now();
        }
        let is_at_end = self.length.is_some_and(|length| (self.position + time(END)) >= length);
        self.phase = match state {
            Some(1) => Phase::Playing,
            Some(2) => Phase::Paused,
            Some(-1) => Phase::Ended,
            // TVs also say this while they load.
            Some(0) if is_at_end => Phase::Ended,
            Some(_) => Phase::Buffering,
            None => self.phase,
        };
    }

    fn now(&self) -> Duration {
        self.playback().map_or(self.position, |playback| playback.position_now())
    }

    pub fn playback(&self) -> Option<Playback> {
        Some(Playback {
            video: Video { id: self.video?, is_short: false },
            phase: if self.has_ad { Phase::Ad } else { self.phase },
            position: self.position,
            at: self.at,
            length: self.length,
            speed: self.speed,
            volume: self.volume.unwrap_or(100),
            is_muted: self.is_muted,
            captions: self.captions.clone().map(|track| Captions { track, translated_to: None }),
            quality: None,
            download: None,
        })
    }

    pub fn queue(&self) -> Queue {
        let is_it = |&at: &usize| self.video.is_some() && self.queue.get(at).copied() == self.video;
        let current = self.index.filter(is_it).or_else(|| (0..self.queue.len()).find(is_it));
        let videos = self.queue.iter().map(|&id| Video { id, is_short: false }).collect();
        Queue { videos, current, next: current.map_or(0, |current| current + 1) }
    }
}

fn whole(number: Option<f64>) -> Option<i64> {
    number.map(|number| number as i64)
}

fn place(number: f64) -> Option<usize> {
    (0.0..MAX_QUEUE as f64).contains(&number).then_some(number as usize)
}

fn time(seconds: f64) -> Duration {
    Duration::from_secs_f64(seconds.clamp(0.0, LONGEST))
}
