use std::ops::Range;
use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use tokio::sync::{Mutex as AsyncMutex, Notify};
use tokio::time::Instant;

use crate::control::Control;
use crate::live::LiveTiming;

// How far from the live edge playback runs, in segments.
const MOST_CHUNKS: u32 = 8;
const STALLS_TO_WIDEN: u32 = 2;
// In segments.
const SAME_STALL: f64 = 0.75;
const STALLS_FORGOTTEN: Duration = Duration::from_secs(300);
// A segment this many targets late may mean that the stream is over.
const OVERDUE: f64 = 3.0;
const FIRST_CHECK: Duration = Duration::from_secs(15);
const LAST_CHECK: Duration = Duration::from_secs(60);
// Close enough for a known segment to tell where another one starts.
const NEARBY: u64 = 100;

// What both tracks know about a live stream: which segments exist and when the next one comes.
pub struct Timeline {
    pub control: Arc<Control>,
    state: Mutex<State>,
    pub changed: Notify,
    // Whoever holds it is finding out which segments there are.
    pub search: AsyncMutex<()>,
}

struct State {
    segment: f64,
    window: f64,
    can_seek: bool,
    is_low_latency: bool,
    chunks: u32,
    head: Option<Head>,
    // The oldest segment that may still be there.
    first: u64,
    anchor: Option<Anchor>,
    appears: Option<Appears>,
    // How much earlier than expected to ask, until that turns out to be too early.
    lead: f64,
    misses: u32,
    is_over: bool,
    stalls: u32,
    last_stall: Option<(Instant, u64)>,
    // After a stall: the segment to wait for before going on.
    hold: Option<u64>,
    next_check: Option<(Instant, Duration)>,
}

#[derive(Clone, Copy)]
struct Head {
    number: u64,
    end: Option<f64>,
    seen: Instant,
}

#[derive(Clone, Copy)]
struct Anchor {
    number: u64,
    start: f64,
}

#[derive(Clone, Copy)]
struct Appears {
    number: u64,
    at: Instant,
}

impl Timeline {
    pub fn new(control: Arc<Control>, timing: &LiveTiming) -> Self {
        let segment = if timing.segment.is_finite() { timing.segment.clamp(0.5, 60.0) } else { 5.0 };
        // One long segment is already more than a low latency stream should wait.
        let chunks = if timing.is_low_latency && segment >= 5.0 { 1 } else { timing.readahead };
        Self {
            control,
            state: Mutex::new(State {
                segment,
                window: timing.window.max(0.0),
                can_seek: timing.is_over || timing.window > 0.0,
                is_low_latency: timing.is_low_latency,
                chunks: chunks.clamp(1, MOST_CHUNKS),
                head: None,
                first: 0,
                anchor: None,
                appears: None,
                lead: segment / 4.0,
                misses: 0,
                is_over: timing.is_over,
                stalls: 0,
                last_stall: None,
                hold: None,
                next_check: None,
            }),
            changed: Notify::new(),
            search: AsyncMutex::default(),
        }
    }

    pub fn note_head(&self, number: u64, end: Option<f64>) {
        let now = Instant::now();
        let mut state = self.state.lock();
        let old = state.head.map(|head| head.number);
        if old.is_some_and(|old| number <= old) {
            return;
        }
        let expected = state.appears.map(|appears| appears.at + state.time_between(appears.number, number));
        let mut at = expected.map_or(now, |expected| expected.min(now));
        if state.lead >= state.segment / 40.0 && old.is_some() {
            at = at.checked_sub(Duration::from_secs_f64(state.lead)).unwrap_or(at);
        }
        state.appears = Some(Appears { number, at });
        state.head = Some(Head { number, end, seen: now });
        state.misses = 0;
        state.next_check = None;
        drop(state);
        self.changed.notify_waiters();
    }

    // A playlist says it. Until then it's only what the stream was opened with.
    pub fn note_length(&self, segment: f64) {
        if segment.is_finite() && segment > 0.0 {
            let segment = segment.clamp(0.5, 60.0);
            let mut state = self.state.lock();
            state.lead *= segment / state.segment;
            state.segment = segment;
        }
    }

    pub fn note_segment(&self, number: u64, start: f64) {
        self.state.lock().anchor = Some(Anchor { number, start });
    }

    // YouTube doesn't have the segment yet.
    pub fn note_missing(&self, number: u64) {
        let mut state = self.state.lock();
        let retry = (state.segment / 10.0).clamp(0.2, 1.0) * f64::from(1_u32 << state.misses.min(6));
        let retry = retry.min(state.segment);
        state.misses += 1;
        state.lead /= 2.0;
        state.appears = Some(Appears { number, at: Instant::now() + Duration::from_secs_f64(retry) });
    }

    pub fn note_gone(&self, number: u64) {
        let mut state = self.state.lock();
        state.first = state.first.max(number + 1);
    }

    pub fn due(&self, number: u64) -> Option<Instant> {
        let state = self.state.lock();
        if state.head.is_some_and(|head| number <= head.number) {
            return None;
        }
        state.appears.map(|appears| appears.at + state.time_between(appears.number, number))
    }

    // Only one track gets to ask whether the stream is over.
    pub fn claim_check(&self) -> bool {
        let now = Instant::now();
        let mut state = self.state.lock();
        let Some(head) = state.head.filter(|_| !state.is_over && state.misses > 0) else { return false };
        let overdue = Duration::from_secs_f64(state.segment * OVERDUE).max(FIRST_CHECK);
        let (at, wait) = state.next_check.unwrap_or((head.seen + overdue, FIRST_CHECK));
        if now < at {
            return false;
        }
        state.next_check = Some((now + wait, (wait * 2).min(LAST_CHECK)));
        true
    }

    pub fn finish(&self, last: Option<u64>) {
        let mut state = self.state.lock();
        state.is_over = true;
        state.hold = None;
        if let (Some(last), Some(head)) = (last, &mut state.head) {
            head.number = last;
        }
        drop(state);
        self.changed.notify_waiters();
    }

    pub fn is_over(&self) -> bool {
        self.state.lock().is_over
    }

    pub fn head(&self) -> Option<u64> {
        self.state.lock().head.map(|head| head.number)
    }

    pub fn has_fresh_head(&self) -> bool {
        let state = self.state.lock();
        state.head.is_some_and(|head| state.is_over || head.seen.elapsed().as_secs_f64() < state.segment)
    }

    pub fn first(&self) -> u64 {
        self.state.lock().first_number()
    }

    pub fn segment(&self) -> f64 {
        self.state.lock().segment
    }

    pub fn start_of(&self, number: u64) -> Option<f64> {
        self.state.lock().start_of(number)
    }

    pub fn number_at(&self, position: f64) -> Option<u64> {
        let state = self.state.lock();
        let head = state.head?;
        let from_head = (position - state.start_of(head.number)?) / state.pace();
        let number = (head.number as f64 + (from_head + 0.01).floor()).max(0.0) as u64;
        Some(number.clamp(state.first_number(), head.number.max(state.first_number())))
    }

    pub fn edge_number(&self) -> Option<u64> {
        let state = self.state.lock();
        let head = state.head?;
        Some((head.number + 1).saturating_sub(u64::from(state.chunks)).max(state.first_number()))
    }

    // Even a stop that's too short for `note_stall` to come from the download.
    pub fn note_stop(&self) {
        if let Some(head) = self.head() {
            self.note_stall(head + 1);
        }
    }

    // `number` came too late, while something was playing.
    pub fn note_stall(&self, number: u64) {
        if !self.control.is_wanted() {
            return;
        }
        let now = Instant::now();
        let mut state = self.state.lock();
        // Both tracks run dry at the same place.
        let is_same = state
            .last_stall
            .is_some_and(|(at, last)| number <= last || (now - at).as_secs_f64() < SAME_STALL * state.segment);
        if state.is_over || is_same {
            return;
        }
        if state.last_stall.is_some_and(|(at, _)| now - at > STALLS_FORGOTTEN) {
            state.stalls = 0;
        }
        state.last_stall = Some((now, number));
        state.stalls += 1;
        // Going on with just this one would stop again right after it.
        state.hold = (!state.is_low_latency).then_some(number + 1);
        if state.stalls >= STALLS_TO_WIDEN && state.chunks < MOST_CHUNKS {
            state.stalls = 0;
            state.chunks += 1;
            state.hold = Some(number + 1);
            log::debug!("widening the live buffer to {} segments", state.chunks);
        }
    }

    pub fn hold(&self) -> Option<u64> {
        self.state.lock().hold
    }

    // For a jump to another place.
    pub fn forget_hold(&self) {
        let mut state = self.state.lock();
        state.hold = None;
        state.last_stall = None;
    }

    pub fn moment(&self) -> Option<Moment> {
        let state = self.state.lock();
        let edge = state.edge()?;
        let chunks = if state.is_over { 0.0 } else { f64::from(state.chunks) * state.segment };
        let end = (edge - chunks).max(0.0);
        let start = state.start_of(state.first_number()).unwrap_or(0.0).max(0.0);
        let start = if state.can_seek { start.min(end) } else { end };
        Some(Moment {
            edge,
            seekable: start..end,
            segment: state.segment,
            latency: chunks + state.segment,
            can_seek: state.can_seek,
            is_low_latency: state.is_low_latency,
            is_over: state.is_over,
        })
    }
}

pub struct Moment {
    pub edge: f64,
    pub seekable: Range<f64>,
    pub segment: f64,
    // The furthest from the edge that playback normally runs.
    pub latency: f64,
    pub can_seek: bool,
    pub is_low_latency: bool,
    pub is_over: bool,
}

// Between two segments.
const LONGEST: Duration = Duration::from_secs(24 * 60 * 60);

impl State {
    // The real length of a segment differs a little from what YouTube says.
    fn pace(&self) -> f64 {
        let average = self.head.and_then(|head| Some(head.end? / (head.number + 1) as f64));
        average.filter(|average| (average / self.segment - 1.0).abs() < 0.2).unwrap_or(self.segment)
    }

    fn time_between(&self, from: u64, to: u64) -> Duration {
        // Both numbers come from YouTube, and a wrong one must not become a time that can't be added.
        let seconds = to.saturating_sub(from) as f64 * self.segment;
        Duration::try_from_secs_f64(seconds).map_or(LONGEST, |time| time.min(LONGEST))
    }

    fn start_of(&self, number: u64) -> Option<f64> {
        let from = |known: u64, start: f64| start + (number as f64 - known as f64) * self.pace();
        let near = self.anchor.filter(|anchor| anchor.number.abs_diff(number) < NEARBY);
        if let Some(anchor) = near {
            return Some(from(anchor.number, anchor.start));
        }
        match (self.head, self.anchor) {
            (Some(Head { number, end: Some(end), .. }), _) => Some(from(number + 1, end)),
            (_, Some(anchor)) => Some(from(anchor.number, anchor.start)),
            (Some(_), None) => Some(number as f64 * self.pace()),
            (None, None) => None,
        }
    }

    fn first_number(&self) -> u64 {
        let Some(head) = self.head.filter(|_| !self.is_over) else { return self.first };
        let kept = self.window.max(f64::from(self.chunks + 3) * self.segment) / self.pace();
        self.first.max((head.number + 1).saturating_sub(kept as u64))
    }

    fn edge(&self) -> Option<f64> {
        let head = self.head?;
        let end = self.start_of(head.number + 1)?;
        if self.is_over {
            return Some(end);
        }
        let passed = head.seen.elapsed().as_secs_f64();
        // Without a miss, the next segments are there and nobody asked for them yet.
        Some(end + if self.misses > 0 { passed.min(self.segment) } else { passed })
    }
}
