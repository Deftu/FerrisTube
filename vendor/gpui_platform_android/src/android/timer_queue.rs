// Changed for FerrisTube. See PATCHES.md.
//! Deadline-ordered queue for `dispatch_after`.

use std::{
    cmp::Ordering,
    collections::BinaryHeap,
    time::{Duration, Instant},
};

/// About a century: far enough that a timer this long never fires, near enough
/// that adding it to any real `Instant` cannot overflow.
const NEVER: Duration = Duration::from_secs(100 * 365 * 24 * 60 * 60);

/// The deadline `duration` after `now`. A duration too long to represent, such as
/// `Duration::MAX`, gives a deadline that never arrives instead of panicking.
pub(crate) fn deadline_after(now: Instant, duration: Duration) -> Instant {
    now.checked_add(duration.min(NEVER)).unwrap_or_else(|| now + Duration::from_secs(24 * 60 * 60))
}

#[derive(Debug)]
pub(crate) struct TimerQueue<T> {
    heap: BinaryHeap<Entry<T>>,
    sequence: u64,
}

impl<T> Default for TimerQueue<T> {
    fn default() -> Self {
        Self { heap: BinaryHeap::new(), sequence: 0 }
    }
}

#[derive(Debug)]
struct Entry<T> {
    deadline: Instant,
    sequence: u64,
    item: T,
}

impl<T> PartialEq for Entry<T> {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}
impl<T> Eq for Entry<T> {}
impl<T> PartialOrd for Entry<T> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl<T> Ord for Entry<T> {
    /// Reversed, so the max-heap yields the earliest deadline first and, among
    /// equal deadlines, the earliest scheduled.
    fn cmp(&self, other: &Self) -> Ordering {
        (other.deadline, other.sequence).cmp(&(self.deadline, self.sequence))
    }
}

impl<T> TimerQueue<T> {
    pub(crate) fn push(&mut self, deadline: Instant, item: T) {
        self.sequence += 1;
        self.heap.push(Entry { deadline, sequence: self.sequence, item });
    }

    /// The earliest deadline still queued.
    pub(crate) fn next_deadline(&self) -> Option<Instant> {
        self.heap.peek().map(|entry| entry.deadline)
    }

    /// Removes and returns the next item whose deadline is at or before `now`.
    pub(crate) fn pop_due(&mut self, now: Instant) -> Option<T> {
        if self.next_deadline()? > now {
            return None;
        }
        self.heap.pop().map(|entry| entry.item)
    }
}
