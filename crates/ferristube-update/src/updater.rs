use std::collections::VecDeque;
use std::future::pending;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use futures::FutureExt;
use futures::future::BoxFuture;
use jiff::{SignedDuration, Timestamp};
use reqwest::Client;
use semver::Version;
use tokio::runtime::Handle;
use tokio::select;
use tokio::sync::{mpsc, watch};
use tokio::time::{Instant, sleep};

use crate::check::{Check, Found};
use crate::clock::Clock;
use crate::destination::{Destination, Loaded};
use crate::kind::Kind;
use crate::load::{Load, blocking};
use crate::memory::Memory;
use crate::problem::{Problem, ProblemKind};
use crate::schedule::Schedule;
use crate::source::Source;
use crate::state::{Offer, Stage, State, Way};

// Timers may stand still while the computer sleeps, so the clock is looked at this often.
const LOOK_INTERVAL: Duration = Duration::from_secs(60);
const SHORTEST_LOOK: Duration = Duration::from_secs(1);
// After sleep, the network needs a moment.
const SLEPT: SignedDuration = SignedDuration::from_mins(3);
const WAKING: Duration = Duration::from_secs(20);
const PROGRESS_INTERVAL: Duration = Duration::from_millis(100);
const LONGEST_PAUSE: Duration = Duration::from_secs(6 * 60 * 60);

pub struct Setup {
    pub runtime: Handle,
    // From `client_builder`.
    pub client: Client,
    pub source: Source,
    pub running: Version,
    // Nothing if this copy can't replace itself.
    pub kind: Option<Kind>,
    // The version of the system, numbers with dots.
    pub system: String,
    // A file.
    pub memory: PathBuf,
    pub destination: Arc<dyn Destination>,
    // Whether it looks by itself.
    pub is_on: bool,
    pub clock: Clock,
}

// Nothing here blocks. It ends with its last copy, and so does a download.
#[derive(Clone)]
pub struct Updater {
    orders: mpsc::UnboundedSender<Order>,
    state: watch::Receiver<State>,
}

enum Order {
    CheckNow,
    SetOn(bool),
    Wake,
    CardShown,
    Dismiss,
    Load,
    Stop,
    WentBack(Version),
}

impl Updater {
    // Looks for a new version right away.
    pub fn open(setup: Setup) -> Self {
        let Setup { runtime, client, source, running, kind, system, memory, destination, is_on, clock } = setup;
        let (orders, received) = mpsc::unbounded_channel();
        let (sender, state) = watch::channel(State::default());
        let check = Arc::new(Check { client, source, running, kind, system });
        let engine = Engine {
            check,
            destination,
            is_on,
            looked: clock().timestamp(),
            clock,
            wakes_until: None,
            path: memory,
            memory: Memory::default(),
            shown_before: None,
            dismissed: None,
            schedule: Schedule::new(None),
            state: sender,
            job: None,
        };
        runtime.spawn(engine.run(received));
        Self { orders, state }
    }

    pub fn state(&self) -> State {
        self.state.borrow().clone()
    }

    pub fn changes(&self) -> watch::Receiver<State> {
        self.state.clone()
    }

    // Works while it's off too. Does nothing during a download.
    pub fn check_now(&self) {
        self.send(Order::CheckNow);
    }

    pub fn set_on(&self, is_on: bool) {
        self.send(Order::SetOn(is_on));
    }

    // For phones, where nothing runs in the background: looks at the clock when the app is back.
    pub fn wake(&self) {
        self.send(Order::Wake);
    }

    // It isn't news any more at the next start.
    pub fn card_shown(&self) {
        self.send(Order::CardShown);
    }

    pub fn dismiss(&self) {
        self.send(Order::Dismiss);
    }

    pub fn load(&self) {
        self.send(Order::Load);
    }

    pub fn stop(&self) {
        self.send(Order::Stop);
    }

    // This version didn't start, and the one before is back.
    pub fn went_back(&self, version: Version) {
        self.send(Order::WentBack(version));
    }

    fn send(&self, order: Order) {
        // It only ends before its last copy if the runtime does.
        let _ = self.orders.send(order);
    }
}

enum Job {
    Check { is_asked: bool, at: Timestamp, since: Instant, work: BoxFuture<'static, Result<Found, Problem>> },
    Load { offer: Arc<Offer>, work: BoxFuture<'static, Result<Loaded, Problem>> },
}

enum Done {
    Check(Result<Found, Problem>),
    Load(Result<Loaded, Problem>),
}

async fn work_on(job: &mut Option<Job>) -> Done {
    match job {
        Some(Job::Check { work, .. }) => Done::Check(work.await),
        Some(Job::Load { work, .. }) => Done::Load(work.await),
        None => pending().await,
    }
}

struct Engine {
    check: Arc<Check>,
    destination: Arc<dyn Destination>,
    is_on: bool,
    clock: Clock,
    looked: Timestamp,
    wakes_until: Option<Instant>,
    path: PathBuf,
    memory: Memory,
    shown_before: Option<Version>,
    dismissed: Option<Version>,
    schedule: Schedule,
    state: watch::Sender<State>,
    job: Option<Job>,
}

impl Engine {
    async fn run(mut self, mut orders: mpsc::UnboundedReceiver<Order>) {
        let path = self.path.clone();
        self.memory = blocking(move || Ok(Memory::load(&path))).await.unwrap_or_default();
        self.shown_before = self.memory.shown.clone();
        self.schedule = Schedule::new(self.memory.paused_until);
        let now = (self.clock)().timestamp();
        let checked = self.memory.checked.filter(|&checked| checked <= now);
        self.change(|state| state.checked = checked);
        loop {
            let wait = self.look();
            select! {
                order = orders.recv() => match order {
                    Some(order) => self.obey(order).await,
                    None => return,
                },
                done = work_on(&mut self.job) => self.finish(done).await,
                () = sleep(wait), if self.job.is_none() && self.is_on => {}
            }
        }
    }

    // Starts a check if it's time for one. Says how long to wait until the next look.
    fn look(&mut self) -> Duration {
        let now = (self.clock)();
        let time = now.timestamp();
        // Only once, as a system that rarely lets the app run looks the same each time.
        if self.wakes_until.is_none() && time.duration_since(self.looked) > SLEPT {
            self.wakes_until = Some(Instant::now() + WAKING);
        }
        self.looked = time;
        if self.job.is_some() || !self.is_on {
            return LOOK_INTERVAL;
        }
        if let Some(end) = self.wakes_until {
            let left = end.saturating_duration_since(Instant::now());
            if !left.is_zero() {
                return left;
            }
            self.wakes_until = None;
        }
        let due = self.schedule.due(&now);
        if due <= time {
            self.start_check(false);
            return LOOK_INTERVAL;
        }
        let left = Duration::try_from(due.duration_since(time)).unwrap_or(LOOK_INTERVAL);
        left.clamp(SHORTEST_LOOK, LOOK_INTERVAL)
    }

    fn start_check(&mut self, is_asked: bool) {
        let work = self.check.clone().run().boxed();
        self.job = Some(Job::Check { is_asked, at: (self.clock)().timestamp(), since: Instant::now(), work });
        self.change(|state| {
            state.is_checking = true;
            if is_asked {
                state.check_problem = None;
            }
        });
    }

    async fn obey(&mut self, order: Order) {
        match order {
            Order::Wake => {}
            Order::CheckNow => match &mut self.job {
                Some(Job::Check { is_asked, .. }) => *is_asked = true,
                Some(Job::Load { .. }) => {}
                None => self.start_check(true),
            },
            Order::SetOn(is_on) => {
                self.is_on = is_on;
                if !is_on && matches!(self.job, Some(Job::Check { is_asked: false, .. })) {
                    self.job = None;
                    self.change(|state| state.is_checking = false);
                }
            }
            Order::CardShown | Order::Dismiss => {
                let version = self.state.borrow().stage.offer().map(|offer| offer.version.clone());
                let Some(version) = version else { return };
                if matches!(order, Order::Dismiss) {
                    self.dismissed = Some(version.clone());
                }
                self.remember(|memory| memory.shown = Some(version)).await;
                self.weigh();
            }
            Order::WentBack(version) => {
                self.remember(|memory| memory.taken_back = Some(version)).await;
                self.weigh();
            }
            Order::Load => self.start_load(),
            Order::Stop => {
                if let Some(Job::Load { offer, .. }) = self.job.take_if(|job| matches!(job, Job::Load { .. })) {
                    log::info!("the download of FerrisTube {} was stopped", offer.version);
                    self.change(|state| state.stage = Stage::Available(offer));
                }
            }
        }
    }

    fn start_load(&mut self) {
        if matches!(self.job, Some(Job::Load { .. })) {
            return;
        }
        let Some(offer) = self.state.borrow().stage.offer().cloned() else { return };
        let Way::Install(package) = &offer.way else { return };
        log::info!("downloading FerrisTube {}", offer.version);
        let urls: Result<VecDeque<_>, _> =
            offer.homes.iter().map(|home| home.file(&offer.version, &package.file)).collect();
        let urls = match urls {
            Ok(urls) => urls,
            Err(problem) => return log::warn!("downloading an update: {problem}"),
        };
        let load = Load {
            client: self.check.client.clone(),
            urls,
            package: package.clone(),
            destination: self.destination.clone(),
        };
        let state = self.state.clone();
        let mut told = None::<Instant>;
        let tell = move |bytes| {
            if bytes > 0 && told.is_some_and(|told| told.elapsed() < PROGRESS_INTERVAL) {
                return;
            }
            told = Some(Instant::now());
            state.send_if_modified(|state| match &mut state.stage {
                Stage::Loading { loaded, .. } if *loaded != bytes => {
                    *loaded = bytes;
                    true
                }
                _ => false,
            });
        };
        // Takes the place of a check, which comes again later.
        self.job = Some(Job::Load { offer: offer.clone(), work: load.run(tell).boxed() });
        self.change(|state| {
            state.is_checking = false;
            state.load_problem = None;
            state.stage = Stage::Loading { offer, loaded: 0 };
        });
    }

    async fn finish(&mut self, done: Done) {
        match (self.job.take(), done) {
            (Some(Job::Check { is_asked, at, since, .. }), Done::Check(result)) => {
                self.finish_check(is_asked, at, since, result).await;
            }
            (Some(Job::Load { offer, .. }), Done::Load(result)) => self.change(|state| match result {
                Ok(loaded) => {
                    log::info!("FerrisTube {} is downloaded and checked", offer.version);
                    state.stage = Stage::Ready { offer, loaded };
                }
                Err(problem) => {
                    log::warn!("downloading an update: {problem}");
                    state.load_problem = Some(problem.kind);
                    state.stage = Stage::Available(offer);
                }
            }),
            _ => {}
        }
    }

    async fn finish_check(&mut self, is_asked: bool, at: Timestamp, since: Instant, result: Result<Found, Problem>) {
        match result {
            Ok(found) => {
                match &found.newest {
                    Some(offer) => log::info!("FerrisTube {} is out", offer.version),
                    None => log::info!("there's no newer version"),
                }
                self.schedule.worked(at, since);
                let stays = self.state.borrow().stage.offer().is_some_and(|offer| found.keeps(offer));
                if found.newest.is_none() && !stays {
                    let destination = self.destination.clone();
                    let cleared = blocking(move || {
                        destination.clear();
                        Ok(())
                    });
                    if let Err(problem) = cleared.await {
                        log::warn!("deleting old packages: {problem}");
                    }
                }
                self.change(|state| {
                    state.checked = Some(at);
                    state.is_checking = false;
                    state.check_problem = None;
                    // What's loaded stays loaded.
                    if !stays {
                        state.load_problem = None;
                        state.stage = found.newest.map_or(Stage::Nothing, |offer| Stage::Available(Arc::new(offer)));
                    }
                });
                self.remember(|memory| {
                    memory.checked = Some(at);
                    memory.paused_until = None;
                })
                .await;
            }
            Err(problem) => {
                log::warn!("looking for a new version: {problem}");
                self.fail_check(is_asked, at, since, problem.kind);
                if let Some(pause) = problem.pause {
                    let pause = SignedDuration::try_from(pause.min(LONGEST_PAUSE)).unwrap_or_default();
                    let end = at.checked_add(pause).ok();
                    self.schedule.paused_until = end;
                    self.remember(|memory| memory.paused_until = end).await;
                }
            }
        }
    }

    fn fail_check(&mut self, is_asked: bool, at: Timestamp, since: Instant, kind: ProblemKind) {
        self.schedule.failed(at, since, kind);
        self.change(|state| {
            state.is_checking = false;
            if is_asked {
                state.check_problem = Some(kind);
            }
        });
    }

    // Weighs it in the same step, so that nobody sees an offer before it's known whether it's news.
    fn change(&self, change: impl FnOnce(&mut State)) {
        self.state.send_if_modified(|state| {
            let before = state.clone();
            change(state);
            state.is_news = state.stage.offer().is_some_and(|offer| self.is_news(offer));
            *state != before
        });
    }

    fn weigh(&self) {
        self.change(|_| ());
    }

    fn is_news(&self, offer: &Offer) -> bool {
        let version = Some(&offer.version);
        !matches!(offer.way, Way::SystemTooOld { .. })
            && version != self.shown_before.as_ref()
            && version != self.dismissed.as_ref()
            && version != self.memory.taken_back.as_ref()
    }

    async fn remember(&mut self, change: impl FnOnce(&mut Memory)) {
        let before = self.memory.clone();
        change(&mut self.memory);
        if self.memory == before {
            return;
        }
        let (memory, path) = (self.memory.clone(), self.path.clone());
        let saved =
            blocking(move || memory.save(&path).map_err(|error| Problem::new(ProblemKind::Disk, format!("{error:#}"))));
        if let Err(problem) = saved.await {
            log::warn!("what's known about updates wasn't saved: {problem}");
        }
    }
}
