use std::time::Instant;

// So many per second, and so many at once after a quiet time.
pub struct Rate {
    per_second: f64,
    most: f64,
    left: f64,
    since: Instant,
}

impl Rate {
    pub fn new((per_second, most): (f64, f64)) -> Self {
        Self { per_second, most, left: most, since: Instant::now() }
    }

    pub fn take(&mut self) -> bool {
        let now = Instant::now();
        let earned = now.duration_since(self.since).as_secs_f64() * self.per_second;
        (self.left, self.since) = ((self.left + earned).min(self.most), now);
        let has_one = self.left >= 1.0;
        self.left -= f64::from(u8::from(has_one));
        has_one
    }
}
