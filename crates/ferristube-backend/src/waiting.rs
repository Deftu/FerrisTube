use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use ferristube_innertube::Upcoming;
use gpui::SharedString;

const DAY: i64 = 24 * 60 * 60;
const SECOND: Duration = Duration::from_secs(1);
// How often to ask while the start is far away. Channels move it.
const RARELY: i64 = 10 * 60;
const SOON: i64 = 15 * 60;

// A stream or premiere that hasn't started, with its countdown.
pub struct Waiting {
    pub upcoming: Upcoming,
    // Reads like "Premieres in 2:05:10".
    pub headline: SharedString,
    check_at: Option<Instant>,
}

pub enum Step {
    // YouTube has to be asked whether it has started.
    Ask,
    // Until the next step.
    Wait(Duration),
}

impl Waiting {
    pub fn new(upcoming: Upcoming) -> Self {
        let mut waiting = Self { upcoming, headline: SharedString::default(), check_at: None };
        waiting.headline = waiting.describe();
        waiting
    }

    // In seconds.
    fn left(&self) -> Option<i64> {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?;
        Some(self.upcoming.starts_at? - i64::try_from(now.as_secs()).ok()?)
    }

    fn describe(&self) -> SharedString {
        let kind = if self.upcoming.is_premiere { "Premieres" } else { "Live" };
        match self.left() {
            Some(left) if left <= 0 => "Waiting for it to start".into(),
            Some(left) if left < DAY => {
                let (hours, minutes, seconds) = (left / 3600, left / 60 % 60, left % 60);
                if hours > 0 {
                    format!("{kind} in {hours}:{minutes:02}:{seconds:02}").into()
                } else {
                    format!("{kind} in {minutes}:{seconds:02}").into()
                }
            }
            _ => {
                let headline = self.upcoming.headline.clone().map(Into::into);
                headline.unwrap_or_else(|| "This video hasn't started yet".into())
            }
        }
    }

    // In seconds.
    fn next_check(&self) -> i64 {
        let soon = self.upcoming.check_after.ceil() as i64;
        match self.left() {
            Some(left) if left > SOON => (left - SOON).min(RARELY).max(soon),
            _ => soon,
        }
    }

    // The seconds only pass while someone can see them. Also returns whether the headline has changed.
    pub fn step(&mut self, is_seen: bool) -> (Step, bool) {
        let now = Instant::now();
        let due = now + Duration::from_secs(self.next_check().max(1).unsigned_abs());
        let check_at = self.check_at.map_or(due, |at| at.min(due));
        self.check_at = Some(check_at);
        let headline = self.describe();
        let is_new = is_seen && self.headline != headline;
        if is_new {
            self.headline = headline;
        }
        let left = check_at.saturating_duration_since(now);
        if left.is_zero() {
            self.check_at = None;
            return (Step::Ask, is_new);
        }
        let is_counting = self.left().is_some_and(|left| (1..=DAY).contains(&left));
        (Step::Wait(if is_seen && is_counting { left.min(SECOND) } else { left }), is_new)
    }

    // For after a time in which nobody counted.
    pub fn come_back(&mut self) {
        if self.left().is_some_and(|left| left <= 0) {
            self.check_at = Some(Instant::now());
        }
    }

    // What YouTube says now. While a reminder is being saved, the answer is too old for it.
    pub fn renew(&mut self, upcoming: Upcoming, is_saving: bool) {
        let reminder = self.upcoming.reminder.take().filter(|_| is_saving);
        self.upcoming = upcoming;
        if reminder.is_some() {
            self.upcoming.reminder = reminder;
        }
    }
}
