use std::sync::Arc;
use std::time::Instant;

use rand::Rng;
use rand::distr::slice::Choose;
use url::Url;

use crate::config::Config;
use crate::live::Live;
use crate::player::{Player, Tracking};

const NONCE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
// A bigger jump between two updates is a seek.
const JUMP: f64 = 1.5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayState {
    Playing,
    Paused,
    Ended,
}

// Goes out as whoever loaded the video, even if someone signs in while it plays.
pub struct Report {
    pub(crate) url: Url,
    pub(crate) user_agent: &'static str,
    pub(crate) config: Arc<Config>,
}

// Puts a video in the watch history and tells YouTube which parts were watched.
pub struct Reports {
    tracking: Tracking,
    user_agent: &'static str,
    config: Arc<Config>,
    live: Option<&'static str>,
    nonce: String,
    opened: Instant,
    started: bool,
    is_repeat: bool,
    segment: Option<Segment>,
    watched: f64,
    next_report: f64,
}

struct Segment {
    start: f64,
    end: f64,
    updated: Instant,
}

impl Reports {
    pub fn new(player: &Player) -> Self {
        let letters = Choose::new(NONCE).expect("the alphabet isn't empty");
        let nonce = rand::rng().sample_iter(letters).take(16).map(|&byte| char::from(byte)).collect();
        let next_report = player.tracking.first_reports.first().copied().unwrap_or(10.0);
        Self {
            tracking: player.tracking.clone(),
            user_agent: player.user_agent,
            config: player.config.clone(),
            live: player.live.as_ref().map(Live::report_name),
            nonce,
            opened: Instant::now(),
            started: false,
            is_repeat: false,
            segment: None,
            watched: 0.0,
            next_report,
        }
    }

    pub fn nonce(&self) -> &str {
        &self.nonce
    }

    // Returns what to send.
    pub fn update(&mut self, position: f64, speed: f64, state: PlayState) -> Vec<Report> {
        let mut reports = Vec::new();
        let now = Instant::now();
        if state == PlayState::Playing && !self.started {
            self.started = true;
            reports.extend(self.report(self.tracking.playback.as_deref(), &[]));
        }
        if let Some(segment) = &mut self.segment {
            let passed = (now - segment.updated).as_secs_f64();
            let is_seek = position < segment.end - 0.1 || position > segment.end + passed * speed + JUMP;
            if !is_seek {
                segment.end = segment.end.max(position);
                segment.updated = now;
                self.watched += passed;
            }
            let is_due = self.watched >= self.next_report;
            if is_seek || is_due || state != PlayState::Playing {
                reports.extend(self.close_segment(state));
            }
            if is_due {
                self.schedule_next();
            }
        }
        if state == PlayState::Playing && self.segment.is_none() {
            self.segment = Some(Segment { start: position, end: position, updated: now });
        }
        reports
    }

    // For a Short that plays again from its start.
    pub fn start_over(&mut self) -> Option<Report> {
        let report = self.close_segment(PlayState::Playing);
        self.is_repeat = true;
        report
    }

    pub fn finish(&mut self) -> Option<Report> {
        self.close_segment(PlayState::Ended)
    }

    fn schedule_next(&mut self) {
        let scheduled = self.tracking.first_reports.iter().copied().find(|&at| at > self.watched);
        self.next_report = scheduled.unwrap_or(self.watched + self.tracking.report_interval);
    }

    fn close_segment(&mut self, state: PlayState) -> Option<Report> {
        let segment = self.segment.take()?;
        if segment.end <= segment.start {
            return None;
        }
        let end = format!("{:.3}", segment.end);
        let mut fields = vec![
            ("cmt", end.clone()),
            ("st", format!("{:.3}", segment.start)),
            ("et", end),
            ("rt", format!("{:.3}", self.opened.elapsed().as_secs_f64())),
            ("state", if state == PlayState::Playing { "playing" } else { "paused" }.to_owned()),
        ];
        if state == PlayState::Ended {
            fields.push(("final", "1".into()));
        }
        if self.is_repeat {
            fields.push(("pe", "1".into()));
        }
        self.report(self.tracking.watch_time.as_deref(), &fields)
    }

    fn report(&self, base: Option<&str>, fields: &[(&str, String)]) -> Option<Report> {
        let mut url = Url::parse(base?).ok()?;
        url.query_pairs_mut()
            .append_pair("ver", "2")
            .append_pair("c", "TVHTML5")
            .append_pair("cpn", &self.nonce)
            .extend_pairs(self.live.map(|live| ("live", live)))
            .extend_pairs(fields);
        Some(Report { url, user_agent: self.user_agent, config: self.config.clone() })
    }
}
