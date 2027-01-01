use std::time::{Duration, Instant};

use gpui::SharedString;

const SECOND: Duration = Duration::from_secs(1);

// Says when a video starts, while it can't yet and its place is empty.
#[derive(Default)]
pub struct Countdown {
    // Empty while there is nothing to wait for, or hardly anything.
    pub text: SharedString,
    // For a screen reader, which would otherwise read out every second.
    pub said: SharedString,
    seconds: u64,
}

impl Countdown {
    // `start` is nothing unless the person is waiting for the video right now. Returns whether the text is another one.
    pub fn follow(&mut self, start: Option<Instant>) -> bool {
        let left = start.map_or(Duration::ZERO, |start| start.saturating_duration_since(Instant::now()));
        let seconds = if left > SECOND { left.as_secs() + u64::from(left.subsec_nanos() > 0) } else { 0 };
        if seconds == self.seconds {
            return false;
        }
        let is_new = self.seconds == 0;
        self.seconds = seconds;
        self.text = if seconds == 0 { SharedString::default() } else { format!("Starts in {seconds} s").into() };
        if is_new || seconds == 0 {
            self.said.clone_from(&self.text);
        }
        true
    }

    pub fn is_on(&self) -> bool {
        self.seconds > 0
    }
}
