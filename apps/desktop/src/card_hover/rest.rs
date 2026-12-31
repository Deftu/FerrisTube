use std::time::{Duration, Instant};

use anyhow::Error;
use ferristube_innertube::Refused;
use ferristube_player::StreamRefused;
use gpui::SharedString;
use reqwest::{Error as RequestError, StatusCode};

// Asking again right away makes a bot check worse.
const SHORTEST: Duration = Duration::from_secs(15 * 60);
const LONGEST: Duration = Duration::from_secs(2 * 60 * 60);
// One can be a lost connection. More in a row aren't.
const MAX_BREAKS: usize = 3;
// What went wrong hours ago says nothing about now.
const IN_A_ROW: Duration = Duration::from_secs(10 * 60);
const REFUSALS: [StatusCode; 2] = [StatusCode::FORBIDDEN, StatusCode::TOO_MANY_REQUESTS];

// While it lasts, YouTube isn't asked for videos that nobody opened.
#[derive(Default)]
pub struct Rest {
    // The latest one, also when it's over. The next is longer, unless something has played.
    span: Option<Span>,
    // Videos that broke off, since one last played. The same one again says nothing about the others.
    broken: Vec<SharedString>,
    broke_at: Option<Instant>,
}

struct Span {
    since: Instant,
    time: Duration,
}

// What a video that didn't load says about the others.
pub enum Fault {
    // It may only have been gone for a moment.
    Connection,
    Video,
    Everything,
    // Something else that can go on for longer, such as a fault of YouTube's.
    Unclear,
}

impl Rest {
    pub fn is_on(&self) -> bool {
        self.span.as_ref().is_some_and(|span| span.since.elapsed() < span.time)
    }

    // Several can be on their way when YouTube refuses. Those that were asked for before count as one.
    pub fn begin(&mut self, asked: Instant) {
        self.broken.clear();
        if self.span.as_ref().is_some_and(|span| asked <= span.since) {
            return;
        }
        let time = self.span.as_ref().map_or(SHORTEST, |span| (span.time * 2).min(LONGEST));
        log::warn!("Previews rest for {} minutes", time.as_secs() / 60);
        self.span = Some(Span { since: Instant::now(), time });
    }

    pub fn on_break(&mut self, video_id: &SharedString, asked: Instant) {
        if self.broke_at.replace(Instant::now()).is_some_and(|last| last.elapsed() > IN_A_ROW) {
            self.broken.clear();
        }
        if !self.broken.contains(video_id) {
            self.broken.push(video_id.clone());
        }
        if self.broken.len() >= MAX_BREAKS {
            self.begin(asked);
        }
    }

    // An answer from before the rest doesn't say that YouTube answers again.
    pub fn on_played(&mut self, answered: Option<Instant>) {
        self.broken.clear();
        self.span.take_if(|span| answered.is_some_and(|answered| answered > span.since));
    }
}

impl Fault {
    pub fn of(error: &Error) -> Self {
        if let Some(refused) = error.downcast_ref::<Refused>() {
            return if refused.is_bot_check() { Self::Everything } else { Self::Video };
        }
        let Some(request) = error.chain().find_map(|cause| cause.downcast_ref::<RequestError>()) else {
            return Self::Unclear;
        };
        match request.status() {
            Some(status) if REFUSALS.contains(&status) => Self::Everything,
            None if !request.is_decode() => Self::Connection,
            _ => Self::Unclear,
        }
    }
}

// A playback only keeps the text of its error.
pub fn is_refused_stream(error: &str) -> bool {
    REFUSALS.iter().any(|&status| error.contains(&StreamRefused(status).to_string()))
}
