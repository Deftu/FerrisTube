// Changed for FerrisTube. See PATCHES.md.
//! Spacing out GPU recovery attempts. Each failed attempt can block the main thread
//! (wgpu waits before rebuilding a lost context), so retrying every frame would
//! starve input and lifecycle callbacks until Android reports the app not responding.

use std::time::{Duration, Instant};

const FIRST_DELAY: Duration = Duration::from_millis(500);
const MAX_DELAY: Duration = Duration::from_secs(8);

#[derive(Debug)]
pub(crate) struct Backoff {
    next_attempt: Option<Instant>,
    delay: Duration,
}

impl Default for Backoff {
    fn default() -> Self {
        Self { next_attempt: None, delay: FIRST_DELAY }
    }
}

impl Backoff {
    /// Whether to try again now.
    pub(crate) fn ready(&self, now: Instant) -> bool {
        self.next_attempt.is_none_or(|next| now >= next)
    }

    /// An attempt failed: wait before the next one, twice as long each time.
    pub(crate) fn failed(&mut self, now: Instant) {
        self.next_attempt = Some(now + self.delay);
        self.delay = (self.delay * 2).min(MAX_DELAY);
    }

    /// An attempt succeeded: a later failure starts over with a short delay.
    pub(crate) fn succeeded(&mut self) {
        *self = Self::default();
    }
}
