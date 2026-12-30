use std::time::{SystemTime, UNIX_EPOCH};

use ferristube_overlay::Playing;
use gpui::{App, SharedString};

use crate::discord::{Moment, Shareable, Source};
use crate::streamer::{is_hidden_channel, without_handles};

// In seconds. A smaller jump is only the clock being read at another moment, or a short wait for the network.
const JUMP: f64 = 0.75;

// What the page was told last. It counts on from there, so it only hears about what is different.
pub struct Shown {
    pub source: Source,
    pub video_id: String,
    // As YouTube has them. In `playing` they show nothing of the person that Streamer mode keeps to itself.
    title: SharedString,
    channel: String,
    channel_id: SharedString,
    pub playing: Playing,
}

impl Shown {
    pub fn new(source: Source, video: &Shareable, moment: Moment, is_paused: bool, cx: &App) -> Self {
        let mut shown = Self {
            source,
            video_id: video.video_id.clone(),
            title: video.title.clone().into(),
            channel: video.channel.clone(),
            channel_id: video.channel_id.clone().into(),
            playing: Playing {
                title: String::new(),
                channel: None,
                position: moment.position,
                at: now(),
                duration: (moment.duration > 0.0).then_some(moment.duration),
                speed: moment.speed,
                is_paused,
            },
        };
        shown.disguise(cx);
        shown
    }

    pub fn disguise(&mut self, cx: &App) {
        self.playing.title = without_handles(&self.title, cx).to_string();
        let is_shown = !self.channel.is_empty() && !is_hidden_channel(Some(&self.channel_id), cx);
        self.playing.channel = is_shown.then(|| self.channel.clone());
    }

    pub fn is_still(&self, video: &Shareable, moment: Moment, is_paused: bool) -> bool {
        let playing = &self.playing;
        let duration = playing.duration.unwrap_or_default();
        self.video_id == video.video_id
            && self.title == video.title
            && self.channel == video.channel
            && playing.is_paused == is_paused
            && playing.speed == moment.speed
            && (duration - moment.duration.max(0.0)).abs() < JUMP
            // Nobody sees where a live stream is.
            && (duration == 0.0 || (self.position() - moment.position).abs() < JUMP)
    }

    fn position(&self) -> f64 {
        let playing = &self.playing;
        let passed = if playing.is_paused { 0.0 } else { (now() - playing.at) as f64 / 1000.0 * playing.speed };
        playing.position + passed
    }
}

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_millis() as i64)
}
