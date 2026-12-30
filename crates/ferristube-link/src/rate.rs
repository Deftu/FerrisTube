use std::time::Duration;

use tokio::time::Instant;

// Lets a burst through, then a steady number per second.
pub struct Rate {
    per_second: f32,
    burst: f32,
    left: f32,
    checked: Instant,
}

impl Rate {
    pub fn new(per_second: f32, burst: f32) -> Self {
        Self { per_second, burst, left: burst, checked: Instant::now() }
    }

    pub fn take(&mut self, cost: f32) -> bool {
        self.refill();
        self.left -= cost;
        self.left >= 0.0
    }

    pub fn wait(&mut self) -> Duration {
        self.refill();
        self.left -= 1.0;
        Duration::from_secs_f32((-self.left / self.per_second).max(0.0))
    }

    fn refill(&mut self) {
        let now = Instant::now();
        let gained = now.duration_since(self.checked).as_secs_f32() * self.per_second;
        self.left = (self.left + gained).min(self.burst);
        self.checked = now;
    }
}
