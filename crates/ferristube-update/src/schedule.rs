use std::hash::{BuildHasher, RandomState};
use std::time::Duration;

use jiff::{SignedDuration, Timestamp, ZonedDateTime};
use tokio::time::Instant;

use crate::problem::ProblemKind;

const HOURS: [i8; 4] = [0, 6, 12, 18];
const LONGEST: SignedDuration = SignedDuration::from_hours(6);
const LONGEST_RUNNING: Duration = Duration::from_secs(6 * 60 * 60);
// A check this fresh makes the next of the fixed times unnecessary.
const FRESH: SignedDuration = SignedDuration::from_mins(30);
const AGAIN: SignedDuration = SignedDuration::from_mins(30);
// Clocks are corrected by a little all the time.
const TOLERANCE: SignedDuration = SignedDuration::from_mins(1);
const MOST_DELAY: u64 = 10 * 60;

// Says when to look for updates by itself: at the start, at fixed hours of the local time, and never more than six hours
// after the last check that worked.
pub struct Schedule {
    // Stays the same while the app runs, so that not all of them ask in the same second.
    delay: SignedDuration,
    last: Option<Last>,
    pub paused_until: Option<Timestamp>,
}

struct Last {
    at: Timestamp,
    // Goes on evenly when somebody changes the clock.
    since: Instant,
    next: Next,
}

#[derive(Clone, Copy, PartialEq)]
enum Next {
    AfterSuccess,
    Soon,
    AtFixedHour,
}

impl Schedule {
    pub fn new(paused_until: Option<Timestamp>) -> Self {
        let delay = RandomState::new().hash_one(0) % MOST_DELAY;
        Self { delay: SignedDuration::from_secs(delay.cast_signed()), last: None, paused_until }
    }

    pub fn worked(&mut self, at: Timestamp, since: Instant) {
        self.last = Some(Last { at, since, next: Next::AfterSuccess });
        self.paused_until = None;
    }

    // Without a connection nobody was bothered, so it's worth trying until there is one. Anything else gets one more try.
    pub fn failed(&mut self, at: Timestamp, since: Instant, kind: ProblemKind) {
        let had_second_try = self.last.as_ref().is_some_and(|last| last.next == Next::Soon);
        let next = if kind == ProblemKind::NoConnection || !had_second_try { Next::Soon } else { Next::AtFixedHour };
        self.last = Some(Last { at, since, next });
    }

    pub fn due(&self, now: &ZonedDateTime) -> Timestamp {
        let time = now.timestamp();
        let due = match &self.last {
            None => time,
            // The clock was wrong then or is now, or it stands still.
            Some(last) if last.at > later(time, TOLERANCE) || last.since.elapsed() >= LONGEST_RUNNING => time,
            Some(last) => match last.next {
                Next::AfterSuccess => self.fixed_hour_after(later(last.at, FRESH), now).min(later(last.at, LONGEST)),
                Next::Soon => later(last.at, AGAIN),
                Next::AtFixedHour => self.fixed_hour_after(last.at, now),
            },
        };
        match self.paused_until {
            // A longer break than anybody gets comes from a wrong clock.
            Some(end) if end <= later(time, LONGEST) => due.max(end),
            _ => due,
        }
    }

    fn fixed_hour_after(&self, time: Timestamp, now: &ZonedDateTime) -> Timestamp {
        let zone = now.time_zone();
        let today = time.to_zoned_datetime(zone.clone()).date();
        let days = [Some(today), today.tomorrow().ok()].into_iter().flatten();
        days.flat_map(|day| HOURS.map(|hour| day.at(hour, 0, 0, 0)))
            .filter_map(|hour| Some(later(hour.to_zoned_datetime(zone.clone()).ok()?.timestamp(), self.delay)))
            .find(|&due| due > time)
            .unwrap_or_else(|| later(time, LONGEST))
    }
}

fn later(time: Timestamp, by: SignedDuration) -> Timestamp {
    time.checked_add(by).unwrap_or(Timestamp::MAX)
}
