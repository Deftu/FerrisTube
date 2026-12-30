use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::*};
use std::time::Instant;

static ORIGIN: LazyLock<Instant> = LazyLock::new(Instant::now);

pub fn now_nanos() -> u64 {
    ORIGIN.elapsed().as_nanos() as u64
}

// Only atomics: the audio callback must never wait for a lock.
pub struct Control {
    wanted: AtomicBool,
    stopped: AtomicBool,
    video_ready: AtomicBool,
    pub primed: AtomicBool,
    // Something ran out while it was playing.
    dry: AtomicBool,
    // What the ring still holds is out of date, and the writer hasn't marked it for discarding yet.
    outdated: AtomicBool,
    gain: AtomicU32,
    rate: AtomicU32,
    pub read: AtomicU64,
    // The frame that sound last started from. Everything before it has been heard.
    pub started: AtomicU64,
    discard_until: AtomicU64,
    end: AtomicU64,
    pub anchor: Anchor,
}

#[derive(Default)]
pub struct Anchor {
    // Odd while the callback is writing.
    version: AtomicU32,
    frame: AtomicU64,
    at: AtomicU64,
}

impl Anchor {
    pub fn store(&self, frame: u64, at: u64) {
        self.version.fetch_add(1, AcqRel);
        self.frame.store(frame, Release);
        self.at.store(at, Release);
        self.version.fetch_add(1, Release);
    }

    fn load(&self) -> (u64, u64) {
        loop {
            let before = self.version.load(Acquire);
            let value = (self.frame.load(Acquire), self.at.load(Acquire));
            if before.is_multiple_of(2) && self.version.load(Acquire) == before {
                return value;
            }
            std::hint::spin_loop();
        }
    }
}

impl Control {
    pub fn new(wanted: bool, gain: f32) -> Self {
        Self {
            wanted: AtomicBool::new(wanted),
            stopped: AtomicBool::new(false),
            video_ready: AtomicBool::new(false),
            primed: AtomicBool::new(false),
            dry: AtomicBool::new(false),
            outdated: AtomicBool::new(false),
            gain: AtomicU32::new(gain.to_bits()),
            rate: AtomicU32::new(48_000),
            read: AtomicU64::new(0),
            started: AtomicU64::new(0),
            discard_until: AtomicU64::new(0),
            end: AtomicU64::new(u64::MAX),
            anchor: Anchor::default(),
        }
    }

    pub fn set_wanted(&self, wanted: bool) {
        self.wanted.store(wanted, Release);
    }

    pub fn is_wanted(&self) -> bool {
        self.wanted.load(Acquire) && !self.stopped.load(Acquire)
    }

    pub fn stop(&self) {
        self.stopped.store(true, Release);
    }

    pub fn set_video_ready(&self, ready: bool) {
        self.video_ready.store(ready, Release);
    }

    pub fn is_ready(&self) -> bool {
        self.video_ready.load(Acquire) && self.primed.load(Acquire) && !self.outdated.load(Acquire)
    }

    pub fn run_dry(&self) {
        self.dry.store(true, Release);
    }

    // Whether that happened since the last call.
    pub fn take_dry(&self) -> bool {
        self.dry.swap(false, AcqRel)
    }

    pub fn set_gain(&self, gain: f32) {
        self.gain.store(gain.to_bits(), Release);
    }

    pub fn gain(&self) -> f32 {
        f32::from_bits(self.gain.load(Relaxed))
    }

    pub fn attach(&self, rate: u32) -> u64 {
        let read = self.read.load(Acquire);
        self.rate.store(rate, Release);
        self.discard_until.store(read, Release);
        self.primed.store(false, Release);
        self.started.store(read, Release);
        self.anchor.store(read, now_nanos());
        read
    }

    pub fn outdate(&self) {
        self.outdated.store(true, Release);
    }

    pub fn discard(&self, until: u64) {
        self.end.store(u64::MAX, Release);
        self.primed.store(false, Release);
        self.discard_until.store(until, Release);
        self.dry.store(false, Release);
        self.outdated.store(false, Release);
    }

    // The frame to discard up to, or `None` while that isn't known yet.
    pub fn discard_until(&self) -> Option<u64> {
        let outdated = self.outdated.load(Acquire);
        let until = self.discard_until.load(Acquire);
        (!outdated).then_some(until)
    }

    pub fn finish(&self, end: u64) {
        self.end.store(end, Release);
    }

    pub fn is_finished(&self) -> bool {
        self.end.load(Acquire) != u64::MAX
    }

    pub fn has_ended(&self) -> bool {
        self.heard() >= self.end.load(Acquire)
    }

    pub fn heard(&self) -> u64 {
        // The anchor is usually a moment in the future, when the device reaches that frame.
        let (frame, at) = self.anchor.load();
        let since = i128::from(now_nanos()) - i128::from(at);
        let passed = since * i128::from(self.rate.load(Acquire)) / 1_000_000_000;
        let started = self.started.load(Acquire);
        let last = self.read.load(Acquire).min(self.end.load(Acquire));
        (i128::from(frame) + passed).max(i128::from(started)).min(i128::from(last)) as u64
    }
}
