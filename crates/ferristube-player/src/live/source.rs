use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Error, Result, anyhow, bail};
use ffmpeg_next::ffi::AVMediaType;
use parking_lot::{Condvar, Mutex};
use reqwest::Client;
use tokio::runtime::Handle;
use tokio::sync::Notify;
use tokio::task::AbortHandle;
use tokio::time::{Instant, sleep, sleep_until};

use crate::fetch::StreamRefused;
use crate::input::Input;
use crate::live::input::SegmentInput;
use crate::live::numbered;
use crate::live::playlist::Playlist;
use crate::live::segment::Segment;
use crate::live::timeline::Timeline;
use crate::live::{LiveAddress, LiveTrack};
use crate::source::Source;

const KEPT_AHEAD: f64 = 40.0;
const MOST_AHEAD: usize = 48 << 20;
const LEAST_AHEAD: usize = 2;
// Decoded pictures and sound run out this long after the last segment did.
const PICTURE_LEFT: Duration = Duration::from_millis(200);
const SOUND_LEFT: Duration = Duration::from_millis(700);
// About a minute. A normal video gives up sooner, but a live stream has nowhere else to go.
const MAX_ATTEMPTS: u32 = 18;
const LONGEST_PAUSE: Duration = Duration::from_secs(4);
const MAX_RENEWALS: u32 = 4;
const RENEWAL_LASTS: Duration = Duration::from_secs(30);
const TRIES_FOR_A_HOLE: u32 = 3;
const HOLE_RETRY: Duration = Duration::from_millis(300);
// After this many missing segments in a row it takes larger steps.
const LONG_HOLE: u32 = 4;
const MAX_HOLES: u32 = 12;
const LONGEST_HOLE: Duration = Duration::from_secs(30);

pub enum Fetched {
    Data(Vec<u8>),
    // Either it doesn't exist yet or it's gone.
    Missing,
}

#[derive(Clone, Copy)]
pub enum Target {
    Edge,
    Position(f64),
    Number(u64),
}

// Downloads the segments of one track, a few ahead of whoever reads them.
pub struct SegmentSource {
    shared: Arc<Shared>,
    download: AbortHandle,
}

struct Shared {
    state: Mutex<State>,
    timeline: Arc<Timeline>,
    readable: Condvar,
    wanted: Notify,
    time_left: Duration,
}

#[derive(Default)]
struct State {
    segments: VecDeque<Arc<Segment>>,
    // Which one to read next.
    cursor: u64,
    // Which one to download next.
    fetch: u64,
    // Not settled yet, because it needs to be known which segments there are.
    target: Option<Target>,
    restarts: u64,
    has_read: bool,
    is_finished: bool,
    waiting: bool,
    interrupted: bool,
    closed: bool,
    error: Option<String>,
    has_failed: bool,
}

impl SegmentSource {
    pub fn open(
        runtime: &Handle,
        client: Client,
        track: LiveTrack,
        kind: AVMediaType,
        timeline: Arc<Timeline>,
    ) -> Self {
        let shared = Arc::new(Shared {
            state: Mutex::default(),
            timeline,
            readable: Condvar::new(),
            wanted: Notify::new(),
            time_left: if kind == AVMediaType::AVMEDIA_TYPE_VIDEO { PICTURE_LEFT } else { SOUND_LEFT },
        });
        let download = Download {
            client,
            track,
            shared: shared.clone(),
            playlist: Playlist::default(),
            attempts: 0,
            renewals: 0,
            renewed: None,
            holes: 0,
            hole_since: Instant::now(),
            tries: 0,
        };
        let download = runtime.spawn(download.run()).abort_handle();
        Self { shared, download }
    }

    pub fn timeline(&self) -> &Arc<Timeline> {
        &self.shared.timeline
    }

    pub fn is_interrupted(&self) -> bool {
        let state = self.shared.state.lock();
        state.interrupted || state.closed
    }

    pub fn seek(&self, target: Target) {
        let mut state = self.shared.state.lock();
        state.has_read = false;
        state.target = None;
        let number = match target {
            Target::Edge => None,
            Target::Position(position) => self.shared.timeline.number_at(position),
            Target::Number(number) => Some(number),
        };
        match number {
            Some(number) => state.place(number),
            None => {
                state.place(u64::MAX);
                state.target = Some(target);
            }
        }
        drop(state);
        self.shared.wanted.notify_one();
    }

    // Blocks until the next segment is there. `None` is the end of the stream.
    pub fn next(&self) -> Result<Option<Arc<Segment>>> {
        let shared = &*self.shared;
        let mut state = shared.state.lock();
        let mut has_stalled = false;
        loop {
            if state.interrupted || state.closed {
                bail!("the read was interrupted");
            }
            if state.target.is_none() {
                let hold = shared.timeline.hold();
                if let Some(segment) = state.readable(hold) {
                    state.cursor = segment.number + 1;
                    state.has_read = true;
                    state.segments.retain(|kept| kept.number >= segment.number);
                    drop(state);
                    shared.wanted.notify_one();
                    return Ok(Some(segment));
                }
                if state.is_finished {
                    return Ok(None);
                }
            }
            if let Some(error) = state.error.clone() {
                state.has_failed = true;
                bail!(error);
            }
            state.waiting = true;
            if has_stalled || !state.has_read {
                shared.readable.wait(&mut state);
            } else if shared.readable.wait_for(&mut state, shared.time_left).timed_out() {
                has_stalled = true;
                shared.timeline.note_stall(state.cursor);
            }
            state.waiting = false;
        }
    }
}

impl Source for SegmentSource {
    fn open(self: Arc<Self>, kind: AVMediaType, start: Option<f64>) -> Result<Input> {
        Ok(Input::Live(Box::new(SegmentInput::open(self, kind, start)?)))
    }

    fn buffered(&self, duration: f64) -> f64 {
        let state = self.shared.state.lock();
        if state.target.is_some() {
            return 0.0;
        }
        let end = state.segments.back().map_or(state.cursor, |last| last.number + 1);
        self.shared.timeline.start_of(end).map_or(0.0, |end| end.clamp(0.0, duration))
    }

    fn is_waiting(&self) -> bool {
        self.shared.state.lock().waiting
    }

    fn failure(&self) -> Option<String> {
        let state = self.shared.state.lock();
        state.error.clone().filter(|_| state.has_failed)
    }

    fn interrupt(&self) {
        self.shared.state.lock().interrupted = true;
        self.shared.readable.notify_all();
    }

    fn resume(&self) {
        let mut state = self.shared.state.lock();
        state.interrupted = false;
        state.error = None;
        state.has_failed = false;
        drop(state);
        self.shared.wanted.notify_one();
    }

    fn is_closed(&self) -> bool {
        self.shared.state.lock().closed
    }

    fn close(&self) {
        self.shared.state.lock().closed = true;
        self.shared.readable.notify_all();
        self.download.abort();
    }
}

impl Drop for SegmentSource {
    fn drop(&mut self) {
        self.close();
    }
}

impl State {
    fn place(&mut self, number: u64) {
        self.cursor = number;
        if self.segments.iter().any(|segment| segment.number == number) {
            return;
        }
        self.segments.clear();
        self.fetch = number;
        self.is_finished = false;
        self.error = None;
        self.has_failed = false;
        self.restarts += 1;
    }

    fn readable(&self, hold: Option<u64>) -> Option<Arc<Segment>> {
        let segment = self.segments.iter().find(|segment| segment.number >= self.cursor)?;
        let is_held = hold.is_some_and(|hold| {
            segment.number + 1 == hold && self.segments.back().is_some_and(|last| last.number < hold)
        });
        (!is_held || self.is_finished).then(|| segment.clone())
    }

    fn has_enough(&self, segment: f64) -> bool {
        let ahead = self.segments.iter().filter(|segment| segment.number >= self.cursor);
        let (count, bytes) = ahead.fold((0, 0), |(count, bytes), segment| (count + 1, bytes + segment.data.len()));
        count >= LEAST_AHEAD && (bytes >= MOST_AHEAD || count as f64 * segment >= KEPT_AHEAD)
    }
}

enum Step {
    Locate(Target),
    Fetch { number: u64, restarts: u64 },
    Sleep(Instant),
    Wait,
}

impl Shared {
    fn next_step(&self) -> Step {
        let mut state = self.state.lock();
        if let Some(target) = state.target {
            return if state.error.is_some() { Step::Wait } else { Step::Locate(target) };
        }
        let is_finished = self.timeline.is_over() && self.timeline.head().is_none_or(|head| state.fetch > head);
        if is_finished != state.is_finished {
            state.is_finished = is_finished;
            self.readable.notify_all();
        }
        // Nobody has asked for a place yet.
        let is_idle = state.restarts == 0;
        if is_idle || is_finished || state.error.is_some() || state.has_enough(self.timeline.segment()) {
            return Step::Wait;
        }
        state.fetch = state.fetch.max(self.timeline.first());
        match self.timeline.due(state.fetch) {
            Some(due) if due > Instant::now() => Step::Sleep(due),
            _ => Step::Fetch { number: state.fetch, restarts: state.restarts },
        }
    }

    // Returns once something other than `restarts` is wanted.
    async fn moved(&self, restarts: u64) {
        while self.state.lock().restarts == restarts {
            self.wanted.notified().await;
        }
    }

    fn append(&self, segment: Segment, restarts: u64) {
        let mut state = self.state.lock();
        if state.restarts != restarts {
            return;
        }
        state.fetch = segment.number + 1;
        state.segments.push_back(Arc::new(segment));
        drop(state);
        self.readable.notify_all();
    }

    fn skip_to(&self, number: u64, restarts: u64) {
        let mut state = self.state.lock();
        if state.restarts == restarts {
            state.fetch = number;
        }
    }

    fn settle(&self) {
        let mut state = self.state.lock();
        let number = match state.target {
            Some(Target::Edge) => self.timeline.edge_number(),
            Some(Target::Position(position)) => self.timeline.number_at(position),
            Some(Target::Number(number)) => Some(number),
            None => None,
        };
        if let Some(number) = number {
            state.target = None;
            state.place(number);
        }
    }

    fn fail(&self, error: &Error) {
        self.state.lock().error = Some(format!("{error:#}"));
        self.readable.notify_all();
    }
}

struct Download {
    client: Client,
    track: LiveTrack,
    shared: Arc<Shared>,
    playlist: Playlist,
    attempts: u32,
    renewals: u32,
    renewed: Option<Instant>,
    // Missing segments in a row, and how often the current one was asked for.
    holes: u32,
    hole_since: Instant,
    tries: u32,
}

impl Download {
    async fn run(mut self) {
        let shared = self.shared.clone();
        let timeline = shared.timeline.clone();
        loop {
            let changed = timeline.changed.notified();
            tokio::pin!(changed);
            changed.as_mut().enable();
            let done = match shared.next_step() {
                Step::Wait => {
                    tokio::select! {
                        () = shared.wanted.notified() => {}
                        () = changed => {}
                    }
                    continue;
                }
                Step::Sleep(until) => {
                    tokio::select! {
                        () = sleep_until(until) => {}
                        () = shared.wanted.notified() => {}
                        () = changed => {}
                    }
                    continue;
                }
                Step::Locate(target) => self.locate(target).await,
                Step::Fetch { number, restarts } => {
                    tokio::select! {
                        biased;
                        done = self.fetch(number, restarts) => done,
                        () = shared.moved(restarts) => continue,
                    }
                }
            };
            match done {
                Ok(()) => self.attempts = 0,
                Err(error) => self.recover(&error).await,
            }
        }
    }

    async fn locate(&mut self, target: Target) -> Result<()> {
        let shared = self.shared.clone();
        let timeline = &shared.timeline;
        // The other track may be finding out right now.
        let _turn = timeline.search.lock().await;
        let is_known = match target {
            Target::Edge => timeline.has_fresh_head(),
            _ => timeline.head().is_some(),
        };
        if !is_known {
            self.find_head().await?;
        }
        shared.settle();
        Ok(())
    }

    async fn find_head(&mut self) -> Result<()> {
        let timeline = &self.shared.timeline;
        match &self.track.address {
            LiveAddress::Numbered(location) => numbered::find_head(&self.client, location, timeline).await?,
            LiveAddress::Playlist(location) => self.playlist.refresh(&self.client, location, timeline).await?,
        }
        if timeline.head().is_none() {
            bail!("the live stream hasn't started");
        }
        Ok(())
    }

    async fn fetch(&mut self, number: u64, restarts: u64) -> Result<()> {
        let shared = self.shared.clone();
        let timeline = &shared.timeline;
        let fetched = match &self.track.address {
            LiveAddress::Numbered(location) => numbered::fetch(&self.client, location, number, timeline).await?,
            LiveAddress::Playlist(location) => self.playlist.fetch(&self.client, location, number, timeline).await?,
        };
        match fetched {
            Fetched::Data(data) => {
                (self.holes, self.tries) = (0, 0);
                let segment = Segment { number, data };
                // Without a header that says so, a segment that's there is proof enough.
                timeline.note_head(number, None);
                if segment.is_last() {
                    timeline.finish(Some(number));
                }
                shared.append(segment, restarts);
            }
            Fetched::Missing if timeline.head().is_none_or(|head| number > head) => {
                timeline.note_missing(number);
                if timeline.claim_check() {
                    self.renew().await?;
                }
            }
            Fetched::Missing => {
                self.tries += 1;
                if self.holes == 0 && self.tries < TRIES_FOR_A_HOLE {
                    sleep(HOLE_RETRY * self.tries).await;
                    return Ok(());
                }
                self.tries = 0;
                if self.holes == 0 {
                    self.hole_since = Instant::now();
                }
                self.holes += 1;
                if self.holes >= MAX_HOLES && self.hole_since.elapsed() > LONGEST_HOLE {
                    self.holes = 0;
                    shared.fail(&anyhow!("the live stream has no data"));
                    return Ok(());
                }
                log::debug!("a live segment is gone, going on after it");
                let step = 1_u64 << self.holes.saturating_sub(LONG_HOLE).min(16);
                let head = timeline.head().unwrap_or(number);
                shared.skip_to((number + step).min(head.max(number) + 1), restarts);
            }
        }
        Ok(())
    }

    async fn renew(&mut self) -> Result<()> {
        let renewed = (self.track.renew)().await?;
        let has_address = renewed.address.is_some();
        if let Some(address) = renewed.address {
            self.track.address = address;
        }
        if !renewed.is_live {
            if has_address && let Err(error) = self.find_head().await {
                log::debug!("looking for the end of the live stream: {error:#}");
            }
            self.shared.timeline.finish(None);
        }
        Ok(())
    }

    async fn recover(&mut self, error: &Error) {
        self.attempts += 1;
        let mut has_given_up = self.attempts >= MAX_ATTEMPTS && self.shared.state.lock().waiting;
        if error.is::<StreamRefused>() {
            if self.renewed.is_some_and(|at| at.elapsed() > RENEWAL_LASTS) {
                self.renewals = 0;
            }
            self.renewals += 1;
            self.renewed = Some(Instant::now());
            log::info!("the live stream's address no longer works, asking for a new one");
            match self.renew().await {
                Ok(()) if self.renewals == 1 => return,
                Ok(()) => {}
                Err(error) => log::warn!("asking for the live stream again: {error:#}"),
            }
            has_given_up |= self.renewals >= MAX_RENEWALS;
        } else {
            log::warn!("live download failed (attempt {}): {error:#}", self.attempts);
        }
        if has_given_up {
            (self.attempts, self.renewals) = (0, 0);
            self.shared.fail(error);
        } else {
            let pause = Duration::from_millis(250 << self.attempts.min(4)).min(LONGEST_PAUSE);
            tokio::select! {
                () = sleep(pause) => {}
                () = self.shared.wanted.notified() => {}
            }
        }
    }
}
