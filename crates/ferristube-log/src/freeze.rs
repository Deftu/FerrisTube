use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::thread::{Builder, Thread, park, sleep};
use std::time::{Duration, Instant, SystemTime};

use ferristube_log_sys::{is_debugged, main_thread_frames, remember_main_thread};
use jiff::ZonedDateTime;

use crate::logger::mark;
use crate::panics::place;

const TICK: Duration = Duration::from_secs(2);
// Nobody takes that for a slow moment any more.
const FROZEN: Duration = Duration::from_secs(5);
const LOOK_AGAIN: Duration = Duration::from_millis(250);
// The computer has slept, or the system has stopped the whole app.
const GAP: Duration = Duration::from_secs(2);

pub const FREEZE: &str = "== frozen: ";
pub const ANSWERS: &str = "== answers again";

// How often the thread that draws has begun something, and whether it's at it.
static WORKS: AtomicU32 = AtomicU32::new(0);
static IS_BUSY: AtomicBool = AtomicBool::new(false);
// Without a question, a thread that hangs between two pieces of work would look idle.
static ASKED: AtomicU32 = AtomicU32::new(0);
static ANSWERED: AtomicU32 = AtomicU32::new(0);
// While nothing happens in the app, nobody watches, and nothing wakes the processor.
static IS_WATCHING: AtomicBool = AtomicBool::new(true);
static IS_PAUSED: AtomicBool = AtomicBool::new(false);
static WATCHER: OnceLock<Thread> = OnceLock::new();
static PAGE: Mutex<&str> = Mutex::new("first");

// To be called whenever the thread that draws begins something or is done with it. Cheap enough for each event and frame.
pub fn on_work(begins: bool) {
    IS_BUSY.store(begins, Relaxed);
    if begins {
        WORKS.fetch_add(1, Relaxed);
        if !IS_WATCHING.load(Relaxed)
            && !IS_WATCHING.swap(true, Relaxed)
            && let Some(watcher) = WATCHER.get()
        {
            watcher.unpark();
        }
    }
}

// What the thread that draws does when `watch` asks.
pub fn answer() {
    ANSWERED.store(ASKED.load(Relaxed), Relaxed);
}

// While nobody sees the app on a phone, the system may stop it at any time.
pub fn pause_watch(is_paused: bool) {
    IS_PAUSED.store(is_paused, Relaxed);
}

// Says which page is open, by its kind alone.
pub fn went_to(page: &'static str) {
    let before = std::mem::replace(&mut *PAGE.lock().unwrap_or_else(PoisonError::into_inner), page);
    if before != page {
        log::info!(target: "ferristube", "the {page} page is open");
    }
}

// To be called on the thread that draws. `ask` has to make that thread call `answer`.
pub fn watch(ask: impl Fn() + Send + 'static) {
    if WATCHER.get().is_some() {
        return;
    }
    remember_main_thread();
    let started = Builder::new().name("watchdog".into()).spawn(move || {
        loop {
            stay_awake(&ask);
            rest();
        }
    });
    match started {
        Ok(watcher) => drop(WATCHER.set(watcher.thread().clone())),
        Err(error) => log::warn!("nobody notices if the app freezes: {error}"),
    }
}

fn rest() {
    let works = WORKS.load(Relaxed);
    IS_WATCHING.store(false, Relaxed);
    // Something can have begun right before that.
    if works != WORKS.load(Relaxed) {
        IS_WATCHING.store(true, Relaxed);
    }
    while !IS_WATCHING.load(Relaxed) {
        park();
    }
}

// Until nothing happens any more.
fn stay_awake(ask: &impl Fn()) {
    let mut works = WORKS.load(Relaxed);
    let (mut since, mut has_asked) = (None, false);
    loop {
        let tick = Tick::begin();
        sleep(TICK);
        let now = WORKS.load(Relaxed);
        // The answer to a question is work too, and would keep this awake for good.
        let is_new = now.wrapping_sub(works) > u32::from(has_asked);
        works = now;
        if is_new || IS_PAUSED.load(Relaxed) || tick.had_gap(TICK) {
            (since, has_asked) = (None, false);
            answer();
            continue;
        }
        if !is_stuck() {
            if has_asked {
                return;
            }
            has_asked = true;
            ASKED.fetch_add(1, Relaxed);
            ask();
            continue;
        }
        let since = *since.get_or_insert(tick.at);
        if since.elapsed() >= FROZEN {
            tell(since, works);
            return;
        }
    }
}

fn is_stuck() -> bool {
    IS_BUSY.load(Relaxed) || ASKED.load(Relaxed) != ANSWERED.load(Relaxed)
}

// Comes back when the app does.
fn tell(since: Instant, works: u32) {
    let is_told = !is_debugged();
    if is_told {
        let page = *PAGE.lock().unwrap_or_else(PoisonError::into_inner);
        let what = if IS_BUSY.load(Relaxed) { "in the middle of something" } else { "waiting for the system" };
        let now = ZonedDateTime::now().strftime("%Y-%m-%d %H:%M:%S %:z");
        let seconds = since.elapsed().as_secs();
        let mut text = format!("{FREEZE}no answer for {seconds} s, on the {page} page, {what}, {now}\n");
        for (number, address) in main_thread_frames().into_iter().enumerate() {
            text.push_str(&format!("    {number}: {}\n", place(address)));
        }
        mark(text);
    }
    while WORKS.load(Relaxed) == works && is_stuck() {
        sleep(LOOK_AGAIN);
    }
    if is_told {
        mark(format!("{ANSWERS} after {:.1} s\n", since.elapsed().as_secs_f32()));
    }
}

struct Tick {
    at: Instant,
    clock: SystemTime,
}

impl Tick {
    fn begin() -> Self {
        Self { at: Instant::now(), clock: SystemTime::now() }
    }

    // Some systems count the time asleep in one of the clocks, and some in both.
    fn had_gap(&self, expected: Duration) -> bool {
        let passed = self.at.elapsed().max(self.clock.elapsed().unwrap_or_default());
        passed > expected + GAP
    }
}
