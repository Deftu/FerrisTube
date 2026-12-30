use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ferristube_innertube::{Ad, AdEvent};
use ferristube_player::{Phase, Status};

use crate::screen::Screen;

const QUARTILES: [(f64, AdEvent); 3] =
    [(0.25, AdEvent::FirstQuartile), (0.5, AdEvent::Midpoint), (0.75, AdEvent::ThirdQuartile)];
// An ad that doesn't load must not keep the video away for long.
const PATIENCE: Duration = Duration::from_secs(15);

#[derive(Default)]
pub struct AdBreak {
    waiting: VecDeque<Ad>,
    pub count: usize,
    pub number: usize,
    pub current: Option<RunningAd>,
}

pub struct RunningAd {
    pub ad: Ad,
    pub screen: Option<Arc<Screen>>,
    pub normalization: f32,
    pub has_started: bool,
    quartiles: usize,
    position: f64,
    stuck_since: Option<Instant>,
}

impl AdBreak {
    pub fn new(ads: Vec<Ad>) -> Self {
        Self { count: ads.len(), waiting: ads.into(), number: 0, current: None }
    }

    pub fn start_next(&mut self) -> Option<Ad> {
        self.stop();
        let ad = self.waiting.pop_front();
        self.current = ad.clone().map(RunningAd::new);
        self.number += usize::from(ad.is_some());
        ad
    }

    pub fn skip_rest(&mut self) {
        self.waiting.clear();
    }

    pub fn stop(&self) {
        if let Some(screen) = self.current.as_ref().and_then(|ad| ad.screen.as_ref()) {
            screen.playback.stop();
        }
    }
}

impl RunningAd {
    fn new(ad: Ad) -> Self {
        Self {
            ad,
            screen: None,
            normalization: 1.0,
            has_started: false,
            quartiles: 0,
            position: 0.0,
            stuck_since: None,
        }
    }

    // The ad is over after `Complete` or `Error`. There is no status before its stream is known.
    pub fn events(&mut self, status: Option<&Status>) -> Vec<AdEvent> {
        let mut events = Vec::new();
        let is_stuck = self.is_stuck(status);
        let Some(status) = status else {
            events.extend(is_stuck.then_some(AdEvent::Error));
            return events;
        };
        let has_ended = status.phase == Phase::Ended;
        if !self.has_started && (status.phase == Phase::Playing || (has_ended && status.position > 0.0)) {
            self.has_started = true;
            events.extend([AdEvent::Impression, AdEvent::Start]);
        }
        let watched = if status.duration > 0.0 { status.position / status.duration } else { 0.0 };
        while let Some((at, event)) = QUARTILES.get(self.quartiles)
            && self.has_started
            && watched >= *at
        {
            self.quartiles += 1;
            events.push(*event);
        }
        if has_ended {
            events.push(if self.has_started { AdEvent::Complete } else { AdEvent::Error });
        } else if is_stuck || (status.error.is_some() && status.phase != Phase::Paused) {
            // A paused ad waits: going on would start the next one while the user is away.
            events.push(AdEvent::Error);
        }
        events
    }

    fn is_stuck(&mut self, status: Option<&Status>) -> bool {
        let has_moved = status.is_some_and(|status| status.phase == Phase::Paused || status.position != self.position);
        self.position = status.map_or(0.0, |status| status.position);
        if has_moved {
            self.stuck_since = None;
            return false;
        }
        self.stuck_since.get_or_insert_with(Instant::now).elapsed() > PATIENCE
    }

    pub fn seconds_until_skip(&self, position: f64) -> Option<f64> {
        self.ad.skip_after.map(|after| (after - position).max(0.0))
    }
}
