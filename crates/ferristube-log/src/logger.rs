use std::env::var;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, TrySendError, sync_channel};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::thread::{Builder, sleep};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use env_filter::{Builder as FilterBuilder, Filter};
use log::{LevelFilter, Log, Metadata, Record, set_boxed_logger, set_max_level};

use crate::line::Line;
use crate::panics;
use crate::writer::Writer;

// Several seconds of the worst that was ever seen, and a megabyte at most times.
const QUEUE: usize = 4096;
const PATIENCE: Duration = Duration::from_secs(2);
const DAY: u64 = 24 * 60 * 60;

pub enum Message {
    Line(Line),
    // Something of the log itself, which begins at the start of a line.
    Mark(String),
    // Answers once everything before it is in the file.
    Flush(SyncSender<()>),
    // The same, and it's the last one.
    Close(SyncSender<()>),
}

struct Shared {
    sender: SyncSender<Message>,
    // Until the folder is known.
    receiver: Mutex<Option<Receiver<Message>>>,
    // What `RUST_LOG` says, which then decides alone.
    chosen: Option<Filter>,
    // Of the log that isn't a file.
    level: LevelFilter,
}

static SHARED: OnceLock<Shared> = OnceLock::new();
static IS_CLOSED: AtomicBool = AtomicBool::new(false);
// In seconds since 1970. 0 is never.
static DETAILED_UNTIL: AtomicU64 = AtomicU64::new(0);
// Some log that is still there has IDs of videos and channels.
pub static HAS_DETAILS: AtomicBool = AtomicBool::new(false);
// Lines that didn't fit into the queue.
pub static MISSED: AtomicU32 = AtomicU32::new(0);

struct Logger<L>(L);

// To be called first, on the main thread. `others` is where the system's own log goes, with everything up to `level`. What
// is logged before `open` waits for it.
pub fn start(others: impl Log + 'static, level: LevelFilter) {
    let (sender, receiver) = sync_channel(QUEUE);
    let chosen = var("RUST_LOG").ok().map(|text| FilterBuilder::new().parse(&text).build());
    if SHARED.set(Shared { sender, receiver: Mutex::new(Some(receiver)), chosen, level }).is_err() {
        return;
    }
    panics::watch();
    if set_boxed_logger(Box::new(Logger(others))).is_ok() {
        follow_level();
    }
}

// Starts writing into a new file in this folder.
pub fn open(folder: PathBuf, version: &'static str) {
    let Some(receiver) = SHARED.get().and_then(|shared| lock(&shared.receiver).take()) else { return };
    let started = Builder::new().name("log".into()).spawn(move || Writer::new(folder, version).run(&receiver));
    if let Err(error) = started {
        log::warn!("nothing is written into the log's file: {error}");
    }
}

// IDs of videos and channels and more steps are written for a day, or from now on not any more. Returns what to save for
// the next start.
pub fn set_detailed(is_on: bool) -> Option<u64> {
    let until = is_on.then(|| now() + DAY);
    detail_until(until);
    until
}

// What `set_detailed` has returned at an earlier start.
pub fn detail_until(until: Option<u64>) {
    DETAILED_UNTIL.store(until.unwrap_or(0).min(now() + DAY), Ordering::Relaxed);
    if is_detailed() {
        HAS_DETAILS.store(true, Ordering::Relaxed);
    }
    follow_level();
}

// Whether a report would have the IDs of videos and channels that somebody has opened.
pub fn has_details() -> bool {
    HAS_DETAILS.load(Ordering::Relaxed)
}

pub fn is_detailed() -> bool {
    let until = DETAILED_UNTIL.load(Ordering::Relaxed);
    until != 0 && now() < until
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_secs())
}

// Once the day is over, records that nobody wants don't get as far as the logger any more.
pub fn follow_level() {
    let Some(shared) = SHARED.get() else { return };
    let ours = match &shared.chosen {
        _ if IS_CLOSED.load(Ordering::Relaxed) => LevelFilter::Off,
        Some(chosen) => chosen.filter(),
        None if is_detailed() => LevelFilter::Debug,
        None => LevelFilter::Info,
    };
    set_max_level(ours.max(shared.level));
}

impl Shared {
    fn takes(&self, metadata: &Metadata<'_>) -> bool {
        if let Some(chosen) = &self.chosen {
            return chosen.enabled(metadata);
        }
        let target = metadata.target();
        let level = if target.starts_with("ferristube") {
            if is_detailed() { LevelFilter::Debug } else { LevelFilter::Info }
        } else if target.starts_with("gpui_renderer") || is_detailed() {
            // It says which graphics card draws, and with what.
            LevelFilter::Info
        } else {
            LevelFilter::Warn
        };
        metadata.level() <= level
    }
}

impl<L: Log> Log for Logger<L> {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        self.0.enabled(metadata) || SHARED.get().is_some_and(|shared| shared.takes(metadata))
    }

    fn log(&self, record: &Record<'_>) {
        if self.0.enabled(record.metadata()) {
            self.0.log(record);
        }
        let Some(shared) = SHARED.get() else { return };
        if IS_CLOSED.load(Ordering::Relaxed) || !shared.takes(record.metadata()) {
            return;
        }
        if let Err(TrySendError::Full(_)) = shared.sender.try_send(Message::Line(Line::new(record))) {
            MISSED.fetch_add(1, Ordering::Relaxed);
        }
    }

    fn flush(&self) {
        self.0.flush();
        flush(PATIENCE);
    }
}

// Waits until everything so far is in the file, but not for longer than this. For when the program is about to end.
pub fn flush(patience: Duration) -> bool {
    ask(Message::Flush, patience)
}

// At an orderly end. Nothing is written afterwards, and no file is open.
pub fn close() {
    ask(Message::Close, PATIENCE);
    IS_CLOSED.store(true, Ordering::Relaxed);
    follow_level();
}

pub fn mark(text: String) {
    if let Some(shared) = SHARED.get().filter(|_| !IS_CLOSED.load(Ordering::Relaxed)) {
        let _ = shared.sender.try_send(Message::Mark(text));
    }
}

fn ask(message: fn(SyncSender<()>) -> Message, patience: Duration) -> bool {
    let Some(shared) = SHARED.get() else { return false };
    // Nobody would answer.
    if IS_CLOSED.load(Ordering::Relaxed) || lock(&shared.receiver).is_some() {
        return false;
    }
    let (answer, answered) = sync_channel(1);
    let (end, mut message) = (Instant::now() + patience, message(answer));
    while let Err(TrySendError::Full(back)) = shared.sender.try_send(message) {
        if Instant::now() > end {
            return false;
        }
        sleep(Duration::from_millis(1));
        message = back;
    }
    answered.recv_timeout(end.saturating_duration_since(Instant::now())).is_ok()
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
