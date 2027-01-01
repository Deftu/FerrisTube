mod card;
mod moment;
mod words;

use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context as _, Error};
use ferristube_log::last_crash;
use ferristube_update::{
    ByHand, Edition, Installer, Loaded, Offer, Order, PackageFolder, ProblemKind, Setup, Stage, State, TakenBack,
    Updater, Version, Way, system_clock,
};
use futures::channel::oneshot;
use futures::future::select;
use gpui::prelude::*;
use gpui::{App, Context, Entity, Global, SharedString, Subscription, Task, Window};

pub use self::card::{UpdateCard, WIDTH as CARD_WIDTH, must_hide};
use self::words::Deed;
pub use self::words::{RowWords, row_words};
use crate::backend::Backend;
use crate::browser::open_in_browser;
use crate::downloads::{DownloadList, Total};
use crate::fault_report::{ISSUES, Saved, save_report};
use crate::settings::{Folders, Settings};

const LATEST: &str = "https://github.com/Deftu/FerrisTube/releases/latest";
// A window that starts hidden draws nothing.
const LONGEST_START: Duration = Duration::from_secs(5);
// Long enough for the log, and the card waits for a calm moment anyway.
const LOOK_BACK: Duration = Duration::from_secs(1);

type Find = Box<dyn FnOnce() -> Option<Edition> + Send>;

struct Shared(Entity<Updates>);

impl Global for Shared {}

// What the person sees and decides about new versions. Finding and downloading them is up to the `Updater`.
pub struct Updates {
    // Until the window is drawn.
    find: Option<Find>,
    // Whether this copy looks for updates at all.
    is_offered: bool,
    installer: Option<Arc<dyn Installer>>,
    by_hand: Option<ByHand>,
    // What `Step::Failed` is about, if it happened before this start.
    taken_back: Option<TakenBack>,
    running: SharedString,
    updater: Option<Updater>,
    state: State,
    step: Step,
    is_on: bool,
    fault: Fault,
    fault_work: Option<Task<()>>,
    start: Option<Task<()>>,
    follow: Option<Task<()>>,
    check: Option<Task<()>>,
    _subscriptions: [Subscription; 3],
}

// How far a loaded update is on its way in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Idle,
    // Downloads and exports finish first.
    Waiting,
    Due { has_waited: bool },
    Restarting { is_hidden: bool },
    Keeping,
    // It goes in at the next start.
    Kept,
    Failed,
}

// What the card says about the last start, before anything about an update.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Fault {
    #[default]
    None,
    // It crashed.
    Crashed,
    // And the person has saved a report, or couldn't.
    Reported,
    NotSaved,
}

// What the card is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Face {
    Crashed,
    Reported,
    NotReported,
    News,
    Loading,
    LoadFailed(ProblemKind),
    Ready,
    Waiting,
    Restarting,
    Failed,
}

impl Updates {
    // `find` may block. It says nothing for a copy that never looks for updates, which still tells about a failed one.
    pub fn start(
        running: Version,
        taken_back: Option<TakenBack>,
        find: impl FnOnce() -> Option<Edition> + Send + 'static,
        cx: &mut App,
    ) {
        let is_known = taken_back.as_ref().is_some_and(|taken_back| taken_back.why.is_some());
        let updates = cx.new(|cx| {
            let subscriptions = [
                cx.observe_global::<Settings>(Self::follow_settings),
                cx.observe(&DownloadList::of(cx), |this, _, cx| this.go_on(cx)),
                cx.observe(&Total::of(cx), |this, _, cx| this.go_on(cx)),
            ];
            Self {
                find: Some(Box::new(find)),
                is_offered: false,
                installer: None,
                by_hand: None,
                step: if is_known { Step::Failed } else { Step::Idle },
                taken_back,
                running: running.to_string().into(),
                updater: None,
                state: State::default(),
                is_on: cx.global::<Settings>().looks_for_updates,
                fault: Fault::None,
                fault_work: None,
                start: None,
                follow: None,
                check: None,
                _subscriptions: subscriptions,
            }
        });
        cx.set_global(Shared(updates));
    }

    pub fn of(cx: &App) -> Entity<Self> {
        cx.global::<Shared>().0.clone()
    }

    // The first check waits for the window, so that it doesn't slow the start down.
    pub fn open_once_drawn(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(find) = self.find.take() else { return };
        let (drawn, is_drawn) = oneshot::channel::<()>();
        window.on_next_frame(|window, _| window.on_next_frame(|_, _| drop(drawn)));
        let runtime = cx.global::<Backend>().runtime.clone();
        let failed = self.taken_back.as_ref().map(|taken_back| taken_back.version.clone());
        let folders = cx.global::<Folders>();
        let (memory, folder) = (folders.settings.with_file_name("updates.json"), folders.cache.join("updates"));
        self.start = Some(cx.spawn(async move |this, cx| {
            select(is_drawn, cx.background_executor().timer(LONGEST_START)).await;
            let Some(edition) = cx.background_spawn(async move { find() }).await else { return };
            let is_on = this.update(cx, |this, cx| {
                this.meet(&edition, cx);
                this.is_on
            });
            let Ok(is_on) = is_on else { return };
            // Making a client reads the system's certificates.
            let opened = cx.background_spawn(async move {
                let Edition { source, client, running, kind, system, room_to_install, .. } = edition;
                let updater = Updater::open(Setup {
                    runtime,
                    client: client.build().context("making a client for updates")?,
                    source,
                    running,
                    kind,
                    system,
                    memory,
                    destination: Arc::new(PackageFolder::new(folder, room_to_install)),
                    is_on,
                    clock: system_clock(),
                });
                if let Some(failed) = failed {
                    updater.went_back(failed);
                }
                Ok::<_, Error>(updater)
            });
            let opened = opened.await;
            let _ = this.update(cx, |this, cx| match opened {
                Ok(updater) => {
                    updater.set_on(this.is_on);
                    this.follow(updater, cx);
                }
                Err(error) => {
                    log::error!("nobody looks for new versions: {error:#}");
                    this.is_offered = false;
                    cx.notify();
                }
            });
        }));
    }

    fn meet(&mut self, edition: &Edition, cx: &mut Context<Self>) {
        self.is_offered = true;
        self.installer = Some(edition.installer.clone());
        self.running = edition.running.to_string().into();
        self.by_hand = edition.by_hand;
        if self.was_refused() {
            self.step = Step::Failed;
        }
        cx.notify();
    }

    fn follow(&mut self, updater: Updater, cx: &mut Context<Self>) {
        let mut changes = updater.changes();
        self.updater = Some(updater);
        self.follow = Some(cx.spawn(async move |this, cx| {
            loop {
                let state = changes.borrow_and_update().clone();
                if this.update(cx, |this, cx| this.show(state, cx)).is_err() || changes.changed().await.is_err() {
                    break;
                }
            }
        }));
    }

    fn show(&mut self, state: State, cx: &mut Context<Self>) {
        let before = self.percent();
        self.state = state;
        // Nobody sees a few more bytes.
        if before.is_some() && before == self.percent() {
            return;
        }
        // It was taken back, or there is a newer one.
        if !matches!(self.state.stage, Stage::Ready { .. }) && self.step != Step::Failed {
            self.step = Step::Idle;
            self.check = None;
        }
        cx.notify();
    }

    fn follow_settings(&mut self, cx: &mut Context<Self>) {
        let is_on = cx.global::<Settings>().looks_for_updates;
        if is_on != self.is_on {
            self.is_on = is_on;
            if let Some(updater) = &self.updater {
                updater.set_on(is_on);
            }
        }
    }

    fn was_refused(&self) -> bool {
        self.by_hand == Some(ByHand::Drag { was_refused: true })
    }

    // Whether people drag the new version over this one.
    fn is_dragged(&self) -> bool {
        matches!(self.by_hand, Some(ByHand::Drag { .. }))
    }

    pub fn is_offered(&self) -> bool {
        self.is_offered
    }

    // Whether there is a version that this computer can have.
    pub fn has_news(&self) -> bool {
        self.offer().is_some_and(|offer| !matches!(offer.way, Way::SystemTooOld { .. }))
    }

    fn offer(&self) -> Option<&Arc<Offer>> {
        self.state.stage.offer()
    }

    // Nothing unless it's being downloaded.
    fn percent(&self) -> Option<u8> {
        match &self.state.stage {
            Stage::Loading { offer, loaded } => match &offer.way {
                Way::Install(package) => Some((loaded.saturating_mul(100) / package.size.max(1)).min(100) as u8),
                _ => None,
            },
            _ => None,
        }
    }

    fn face(&self) -> Option<Face> {
        match self.fault {
            Fault::None => {}
            Fault::Crashed => return Some(Face::Crashed),
            Fault::Reported => return Some(Face::Reported),
            Fault::NotSaved => return Some(Face::NotReported),
        }
        if self.step == Step::Failed {
            return Some(Face::Failed);
        }
        match &self.state.stage {
            Stage::Nothing => None,
            Stage::Available(_) => match self.state.load_problem {
                Some(problem) => Some(Face::LoadFailed(problem)),
                None => self.state.is_news.then_some(Face::News),
            },
            Stage::Loading { .. } => Some(Face::Loading),
            Stage::Ready { .. } => match self.step {
                Step::Idle => Some(Face::Ready),
                Step::Waiting => Some(Face::Waiting),
                Step::Due { .. } | Step::Restarting { .. } => Some(Face::Restarting),
                _ => None,
            },
        }
    }

    // The log has looked at the last start by the time the window is calm.
    pub fn look_back(&mut self, cx: &mut Context<Self>) {
        self.fault_work = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(LOOK_BACK).await;
            let _ = this.update(cx, |this, cx| {
                if last_crash().is_some() {
                    this.set_fault(Fault::Crashed, cx);
                }
            });
        }));
    }

    fn set_fault(&mut self, fault: Fault, cx: &mut Context<Self>) {
        if self.fault != fault {
            self.fault = fault;
            cx.notify();
        }
    }

    fn save_report(&mut self, keeps_ids: bool, cx: &mut Context<Self>) {
        let saved = save_report(keeps_ids, cx);
        self.fault_work = Some(cx.spawn(async move |this, cx| {
            let saved = saved.await;
            let _ = this.update(cx, |this, cx| match saved {
                Saved::Yes => this.set_fault(Fault::Reported, cx),
                Saved::No => {}
                Saved::Failed => this.set_fault(Fault::NotSaved, cx),
            });
        }));
    }

    pub fn act(&mut self, deed: Deed, cx: &mut Context<Self>) {
        match deed {
            Deed::SaveReport => return self.save_report(true, cx),
            Deed::SaveWithoutIds => return self.save_report(false, cx),
            Deed::ReportFault => {
                open_in_browser(ISSUES, cx);
                return self.set_fault(Fault::None, cx);
            }
            Deed::NoReport => return self.set_fault(Fault::None, cx),
            _ => {}
        }
        let Some(updater) = &self.updater else {
            if deed == Deed::OpenDownloadPage {
                self.has_heard(cx);
                open_in_browser(LATEST, cx);
            }
            return;
        };
        match deed {
            Deed::Check => updater.check_now(),
            Deed::Update | Deed::TryAgain => {
                updater.load();
                self.set_step(Step::Idle, cx);
            }
            Deed::Stop => updater.stop(),
            Deed::ShowNews => {
                if let Some(offer) = self.offer() {
                    open_in_browser(offer.page.as_str(), cx);
                }
            }
            Deed::OpenDownloadPage => {
                self.has_heard(cx);
                open_in_browser(self.offer().map_or(LATEST, |offer| offer.page.as_str()), cx);
            }
            Deed::SaveReport | Deed::SaveWithoutIds | Deed::ReportFault | Deed::NoReport => {}
            Deed::Later => updater.dismiss(),
            // It's still there from the try before.
            Deed::Continue if self.step == Step::Failed => {
                updater.load();
                self.set_step(Step::Idle, cx);
            }
            Deed::Restart | Deed::Continue => {
                self.set_step(Step::Waiting, cx);
                self.start_restart(false, cx);
            }
            Deed::NextStart => self.prepare(Step::Keeping, cx),
            Deed::CancelRestart => self.set_step(Step::Idle, cx),
        }
    }

    fn set_step(&mut self, step: Step, cx: &mut Context<Self>) {
        if self.step != step {
            self.step = step;
            self.forget_taken_back(cx);
            cx.notify();
        }
    }

    // The person knows of the failure, so the next start doesn't tell it again.
    fn has_heard(&self, cx: &App) {
        if self.taken_back.is_some() {
            let path = cx.global::<Folders>().failed_update();
            cx.background_spawn(async move { TakenBack::forget(&path) }).detach();
        }
    }

    fn forget_taken_back(&mut self, cx: &App) {
        self.has_heard(cx);
        self.taken_back = None;
    }

    fn forget_failure(&mut self, cx: &mut Context<Self>) {
        if self.step == Step::Failed {
            self.set_step(Step::Idle, cx);
        }
    }

    fn card_shown(&self) {
        if let Some(updater) = &self.updater {
            updater.card_shown();
        }
    }

    fn go_on(&mut self, cx: &mut Context<Self>) {
        self.start_restart(true, cx);
    }

    fn start_restart(&mut self, has_waited: bool, cx: &mut Context<Self>) {
        if self.step != Step::Waiting {
            return;
        }
        let is_busy = Total::of(cx).read(cx).active() > 0 || DownloadList::of(cx).read(cx).is_exporting();
        if !is_busy {
            self.set_step(Step::Due { has_waited }, cx);
        }
    }

    // It isn't a good moment any more.
    fn postpone(&mut self, cx: &mut Context<Self>) {
        if matches!(self.step, Step::Due { .. }) {
            self.set_step(Step::Idle, cx);
        }
    }

    fn restart(&mut self, is_hidden: bool, cx: &mut Context<Self>) {
        self.prepare(Step::Restarting { is_hidden }, cx);
    }

    fn prepare(&mut self, step: Step, cx: &mut Context<Self>) {
        let (Some(installer), Some(order)) = (self.installer.clone(), self.order()) else {
            return self.set_step(Step::Idle, cx);
        };
        log::info!("getting FerrisTube {} ready to be put in", order.version);
        self.set_step(step, cx);
        let prepared = cx.background_spawn(async move { installer.prepare(&order) });
        self.check = Some(cx.spawn(async move |this, cx| {
            let prepared = prepared.await;
            let _ = this.update(cx, |this, cx| match prepared {
                Ok(prepared) => {
                    if let Step::Restarting { is_hidden } = step {
                        prepared.finish_at_exit(is_hidden);
                        cx.quit();
                    } else {
                        prepared.keep();
                        this.set_step(Step::Kept, cx);
                    }
                }
                Err(problem) => {
                    log::warn!("installing an update: {problem}");
                    this.set_step(Step::Failed, cx);
                }
            });
        }));
    }

    // From what is true right now, as a loaded version can be taken off GitHub again.
    fn order(&self) -> Option<Order> {
        let Stage::Ready { offer, loaded: Loaded::File(path) } = self.updater.as_ref()?.state().stage else {
            return None;
        };
        let Way::Install(package) = &offer.way else { return None };
        Some(Order { version: offer.version.clone(), package: package.clone(), path })
    }
}
