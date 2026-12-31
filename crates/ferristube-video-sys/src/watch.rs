use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use parking_lot::Mutex;

use crate::{Colors, Watcher};

pub const MOST_WATCHED_AREAS: usize = 16;

// A part of the picture that somebody wants to see whenever it changes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WatchedArea {
    // Left, top, width and height, in shares of the picture.
    pub place: [f32; 4],
    // Columns and rows of the cut-out.
    pub size: [u32; 2],
    // How much one small part of it has to differ from the last cut-out, of 255.
    pub threshold: f32,
    // Between two cut-outs, in the video's own time.
    pub pause: Duration,
    // Another cut-out this long after each change, whatever it looks like then.
    pub again: Option<Duration>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CutCause {
    // Nothing is known to compare it with: at the start, after a jump, or in another quality.
    First,
    Changed,
    Again,
}

pub struct CutOut<'a> {
    // Its place in the list of areas.
    pub area: usize,
    pub cause: CutCause,
    // Of the frame that it's from, in seconds.
    pub time: f64,
    // Red, green and blue, row by row.
    pub pixels: &'a [u8],
}

// Takes cut-outs on the thread that decodes, so it mustn't wait for anything.
pub trait CutOutSink: Send + Sync {
    fn take(&self, cut_out: CutOut<'_>);
}

#[derive(Clone)]
pub struct Viewer {
    pub areas: Arc<[WatchedArea]>,
    pub sink: Arc<dyn CutOutSink>,
}

impl Viewer {
    pub fn is_same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.areas, &other.areas) && Arc::ptr_eq(&self.sink, &other.sink)
    }
}

// Between whoever wants to see parts of a video and the threads that decode it.
#[derive(Default)]
pub struct Watch {
    // Goes up with each change, so that a thread only has to compare one number for each frame.
    revision: AtomicU64,
    viewers: Mutex<Arc<[Viewer]>>,
    has_failed: AtomicBool,
}

impl Watch {
    pub fn set(&self, viewers: Arc<[Viewer]>) {
        let mut current = self.viewers.lock();
        *current = viewers;
        self.revision.fetch_add(1, Ordering::Release);
    }

    pub fn revision(&self) -> u64 {
        self.revision.load(Ordering::Acquire)
    }

    pub fn viewers(&self) -> (u64, Arc<[Viewer]>) {
        let current = self.viewers.lock();
        (self.revision(), current.clone())
    }

    // The graphics card can't do it.
    pub fn fail(&self) {
        self.has_failed.store(true, Ordering::Relaxed);
    }

    pub fn has_failed(&self) -> bool {
        self.has_failed.load(Ordering::Relaxed)
    }
}

// Who looks at a frame while it's copied for the window.
pub struct Looks<'a> {
    pub watchers: &'a mut [Watcher],
    pub time: f64,
    pub colors: Colors,
    // Of the picture, which can be a pixel less than what it's stored in.
    pub size: [u32; 2],
}
