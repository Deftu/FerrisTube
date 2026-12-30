use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use parking_lot::{Condvar, Mutex};

/// Ends the rest of the thread that follows the display's refresh rate.
#[derive(Default)]
pub(crate) struct RefreshAlarm {
    has_rung: Mutex<bool>,
    changed: Condvar,
}

impl RefreshAlarm {
    pub(crate) fn ring(&self) {
        *self.has_rung.lock() = true;
        self.changed.notify_one();
    }

    /// Returns at once if it rang since the last call.
    pub(crate) fn wait(&self, at_most: Duration) {
        let mut has_rung = self.has_rung.lock();
        if !*has_rung {
            self.changed.wait_for(&mut has_rung, at_most);
        }
        *has_rung = false;
    }
}

/// Whether a window waits for a frame. It stays that way until the window gets to draw, so a request
/// that comes while it can't isn't lost.
pub(crate) struct FrameDemand {
    is_wanted: AtomicBool,
    /// When it will be wanted, unless something else asks sooner.
    due: Mutex<Option<Instant>>,
    alarm: Arc<RefreshAlarm>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Wanted {
    No,
    Later,
    Now,
}

impl FrameDemand {
    pub(crate) fn new(alarm: Arc<RefreshAlarm>) -> Self {
        Self {
            is_wanted: AtomicBool::new(true),
            due: Mutex::new(None),
            alarm,
        }
    }

    pub(crate) fn ask(&self) {
        if !self.is_wanted.swap(true, Ordering::AcqRel) {
            self.alarm.ring();
        }
    }

    pub(crate) fn ask_after(&self, wait: Duration) {
        let new = Instant::now() + wait;
        let mut due = self.due.lock();
        let is_first = due.is_none();
        *due = Some(due.map_or(new, |old| old.min(new)));
        drop(due);
        if is_first {
            self.alarm.ring();
        }
    }

    pub(crate) fn wanted(&self) -> Wanted {
        if self.is_wanted.load(Ordering::Acquire) {
            return Wanted::Now;
        }
        match *self.due.lock() {
            Some(due) if due <= Instant::now() => Wanted::Now,
            Some(_) => Wanted::Later,
            None => Wanted::No,
        }
    }

    /// Goes before the drawing, which may ask for the next frame.
    pub(crate) fn take(&self) {
        self.is_wanted.store(false, Ordering::Release);
        *self.due.lock() = None;
    }
}
