use std::time::Duration;

// YouTube is never asked more often than this.
const SHORTEST: Duration = Duration::from_secs(300);
const LONGEST: Duration = Duration::from_secs(1800);
// So that not every computer asks at the same moment.
const SPREAD: Duration = Duration::from_secs(60);

// How long to wait between two questions to YouTube.
#[derive(Debug)]
pub struct Pace {
    failures: u32,
    is_stopped: bool,
    pause: Duration,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    Usual,
    // Asking again would only make it worse.
    BotCheck,
}

impl Default for Pace {
    fn default() -> Self {
        Self { failures: 0, is_stopped: false, pause: SHORTEST }.after(0)
    }
}

impl Pace {
    fn after(mut self, failures: u32) -> Self {
        let spread = Duration::from_millis(fastrand::u64(0..=SPREAD.as_millis() as u64));
        self.failures = failures;
        self.pause = SHORTEST.saturating_mul(1 << failures.min(8)).min(LONGEST) + spread;
        self
    }

    pub fn pause(&self) -> Duration {
        self.pause
    }

    // Until the person asks for something themselves.
    pub fn is_stopped(&self) -> bool {
        self.is_stopped
    }

    pub fn succeed(&mut self) {
        *self = Self::default();
    }

    pub fn fail(&mut self, failure: Failure) {
        let is_stopped = self.is_stopped || failure == Failure::BotCheck;
        *self = Self { is_stopped, ..Self::default().after(self.failures + 1) };
    }
}
