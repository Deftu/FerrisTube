use std::{cell::RefCell, collections::VecDeque, time::Duration};

const WINDOW_NANOS: i64 = 1_000_000_000;
/// A longer gap means that there was nothing to draw.
const IDLE_NANOS: i64 = 100_000_000;
const MAX_FRAMES: usize = 256;

/// The frames of the last second.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FrameSummary {
    /// How many frames were drawn.
    pub frames: usize,
    /// How long the main thread took for one, on average.
    pub average: Duration,
    /// How long it took for the slowest one.
    pub worst: Duration,
    /// How many refreshes of the display passed without a frame while something was moving.
    pub missed: usize,
}

struct Frame {
    vsync_nanos: i64,
    took: Duration,
    missed: usize,
}

#[derive(Default)]
pub(crate) struct FrameTimes {
    frames: VecDeque<Frame>,
}

impl FrameTimes {
    pub(crate) fn record(&mut self, vsync_nanos: i64, took: Duration, refresh_rate: f32) {
        let missed = self
            .frames
            .back()
            .map(|last| vsync_nanos - last.vsync_nanos)
            .filter(|gap| (1..IDLE_NANOS).contains(gap) && refresh_rate > 0.0)
            .map_or(0, |gap| {
                let refreshes = (gap as f64 * f64::from(refresh_rate) / 1e9).round() as usize;
                refreshes.saturating_sub(1)
            });
        while self.frames.len() >= MAX_FRAMES
            || self.frames.front().is_some_and(|first| vsync_nanos - first.vsync_nanos >= WINDOW_NANOS)
        {
            self.frames.pop_front();
        }
        self.frames.push_back(Frame { vsync_nanos, took, missed });
    }

    pub(crate) fn summary(&self) -> FrameSummary {
        let frames = self.frames.len();
        if frames == 0 {
            return FrameSummary::default();
        }
        let total: Duration = self.frames.iter().map(|frame| frame.took).sum();
        FrameSummary {
            frames,
            average: total / frames as u32,
            worst: self.frames.iter().map(|frame| frame.took).max().unwrap_or_default(),
            missed: self.frames.iter().map(|frame| frame.missed).sum(),
        }
    }
}

thread_local! {
    static TIMES: RefCell<FrameTimes> = RefCell::default();
}

pub(crate) fn record(vsync_nanos: i64, took: Duration, refresh_rate: f32) {
    TIMES.with_borrow_mut(|times| times.record(vsync_nanos, took, refresh_rate));
}

/// The frames of the last second. For the main thread.
pub fn frame_summary() -> FrameSummary {
    TIMES.with_borrow(FrameTimes::summary)
}
