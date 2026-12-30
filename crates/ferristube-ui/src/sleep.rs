use std::time::{Duration, Instant};

use gpui::SharedString;

use crate::clock;

pub const SLEEP_MINUTES: [u64; 6] = [10, 15, 20, 30, 45, 60];

// When a video pauses by itself.
#[derive(Clone, Copy, PartialEq)]
pub enum SleepPlan {
    // `minutes` until more were added.
    After { minutes: Option<u64>, end: Instant },
    AtEnd,
}

impl SleepPlan {
    pub fn after(minutes: u64) -> Self {
        Self::After { minutes: Some(minutes), end: Instant::now() + Duration::from_secs(minutes * 60) }
    }

    pub fn label(plan: Option<Self>) -> SharedString {
        match plan {
            None => "Off".into(),
            Some(Self::AtEnd) => "End of video".into(),
            Some(Self::After { end, .. }) => time_until(end).into(),
        }
    }
}

pub fn time_until(end: Instant) -> String {
    clock(end.saturating_duration_since(Instant::now()).as_secs_f64().ceil())
}
