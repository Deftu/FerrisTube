mod card;
mod words;

use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context as _, Error};
use ferristube_backend::Backend;
use ferristube_links_sys::Registry;
use ferristube_log::last_crash;
use ferristube_phone_sys::{
    InstallStep, Refusal, SelfUpdate, ask_to_install_updates, install_update, may_install_updates,
};
use ferristube_ui::icons::Icon;
use ferristube_update::{
    Destination, Loaded, Offer, Package, PackageFolder, ProblemKind, Setup, Source, Stage, State, Updater, Version,
    Way, system_clock,
};
use futures::StreamExt;
use futures::channel::oneshot;
use futures::future::select;
use gpui::prelude::*;
use gpui::{App, Context, Entity, Global, SharedString, Subscription, Task, Window};
use reqwest::ClientBuilder;
use url::Url;

pub use self::card::{CardResized, UpdateCard, button};
use self::words::{COST, Deed, PERMISSION};
pub use self::words::{RowWords, row_words};
use crate::Phone;
use crate::connection::Connection;
use crate::downloads::DownloadList;
use crate::fault_report::{ISSUES, Saved, save_report};
use crate::notice::Notice;
use crate::settings::Settings;
use crate::sheet::{Entry, Menu, Sheet};

const LATEST: &str = "https://github.com/Deftu/FerrisTube/releases/latest";
const UNVERIFIED: &str = "https://github.com/Deftu/FerrisTube/blob/main/docs/install.md\
                          #if-android-says-the-developer-isnt-verified";
// A window that nobody sees draws nothing.
const LONGEST_START: Duration = Duration::from_secs(5);
// Long enough for the log, and the card waits for a calm moment anyway.
const LOOK_BACK: Duration = Duration::from_secs(1);

// What this copy of the app is. Nobody looks for updates for a copy that has none.
pub struct Edition {
    pub source: Source,
    // From `client_builder`.
    pub client: ClientBuilder,
    pub running: Version,
    // Nothing on a phone that lets no app replace itself.
    pub own: Option<SelfUpdate>,
    // Whether another app, such as AltStore, puts new versions in.
    pub has_stores: bool,
}

type Find = Box<dyn FnOnce() -> Option<Edition> + Send>;

struct Shared(Entity<Updates>);

impl Global for Shared {}

// What the person sees and decides about new versions. Finding and downloading them is up to the `Updater`.
pub struct Updates {
    // Until the window is drawn.
    find: Option<Find>,
    // Whether this copy looks for updates at all.
    is_offered: bool,
    has_stores: bool,
    running: SharedString,
    updater: Option<Updater>,
    state: State,
    step: Step,
    is_on: bool,
    // The person has said yes to the cost of it.
    may_pay: bool,
    fault: Fault,
    fault_work: Option<Task<()>>,
    start: Option<Task<()>>,
    follow: Option<Task<()>>,
    // While Android's page for the permission is open.
    permission: Option<Task<()>>,
    install: Option<Task<()>>,
    _subscriptions: [Subscription; 2],
}

// How far a loaded update is on its way in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Idle,
    // Downloads finish first.
    Waiting,
    // They have. The person may have begun something else meanwhile.
    Due,
    // It's up to the system now.
    Installing,
    Refused(Refusal),
    // The person said no to the system's question, which throws away what was loaded.
    Lost,
    // The same, or after a refusal, until the updater has heard that it has to load again.
    Again,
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
    Installing,
    Refused(Refusal),
}

impl Updates {
    pub fn start(cx: &mut App) {
        let updates = cx.new(|cx| Self {
            find: None,
            is_offered: false,
            has_stores: false,
            running: SharedString::default(),
            updater: None,
            state: State::default(),
            step: Step::Idle,
            is_on: cx.global::<Settings>().looks_for_updates,
            may_pay: false,
            fault: Fault::None,
            fault_work: None,
            start: None,
            follow: None,
            permission: None,
            install: None,
            _subscriptions: [
                cx.observe_global::<Settings>(Self::follow_settings),
                cx.observe(&DownloadList::of(cx), |this, _, cx| this.go_on(cx)),
            ],
        });
        cx.set_global(Shared(updates));
    }

    pub fn of(cx: &App) -> Entity<Self> {
        cx.global::<Shared>().0.clone()
    }

    // `find` may block. It says nothing for a copy that never looks for updates.
    pub fn look_with(&mut self, find: impl FnOnce() -> Option<Edition> + Send + 'static) {
        self.find = Some(Box::new(find));
    }

    // The first check waits for the window, so that it doesn't slow the start down.
    pub fn open_once_drawn(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(find) = self.find.take() else { return };
        let (drawn, is_drawn) = oneshot::channel::<()>();
        window.on_next_frame(|window, _| window.on_next_frame(|_, _| drop(drawn)));
        let runtime = cx.global::<Backend>().runtime.clone();
        let folders = &cx.global::<Phone>().folders;
        let (memory, folder) = (folders.files.join("updates.json"), folders.cache.join("updates"));
        self.start = Some(cx.spawn(async move |this, cx| {
            select(is_drawn, cx.background_executor().timer(LONGEST_START)).await;
            let Some(edition) = cx.background_spawn(async move { find() }).await else { return };
            let is_on = this.update(cx, |this, cx| {
                this.is_offered = true;
                this.has_stores = edition.has_stores;
                this.running = edition.running.to_string().into();
                cx.notify();
                this.is_on
            });
            let Ok(is_on) = is_on else { return };
            // Making a client reads the system's certificates.
            let opened = cx.background_spawn(async move {
                let Edition { source, client, running, own, .. } = edition;
                let (kind, system, destination) = match own {
                    Some(SelfUpdate { kind, system, destination }) => (Some(kind), system, destination),
                    // Nothing is ever loaded into it.
                    None => (None, String::new(), Arc::new(PackageFolder::new(folder, 0)) as Arc<dyn Destination>),
                };
                let client = client.build().context("making a client for updates")?;
                let clock = system_clock();
                Ok::<_, Error>(Updater::open(Setup {
                    runtime,
                    client,
                    source,
                    running,
                    kind,
                    system,
                    memory,
                    destination,
                    is_on,
                    clock,
                }))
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
        // It was taken back, there is a newer one, or it loads again.
        if !matches!(self.state.stage, Stage::Ready { .. }) || self.step == Step::Again {
            self.step = Step::Idle;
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

    // The app is back on the screen.
    pub fn wake(&mut self, cx: &mut Context<Self>) {
        if let Some(updater) = &self.updater {
            updater.wake();
        }
        // Not every version of Android answers.
        if self.permission.is_some() && may_install_updates() {
            self.on_permission(true, cx);
        }
    }

    pub fn is_offered(&self) -> bool {
        self.is_offered
    }

    // Whether there is a version that this phone can have.
    pub fn has_news(&self) -> bool {
        self.offer().is_some_and(|offer| !matches!(offer.way, Way::SystemTooOld { .. }))
    }

    fn offer(&self) -> Option<&Arc<Offer>> {
        self.state.stage.offer()
    }

    // Nothing if this copy can't install it by itself.
    fn package(&self) -> Option<&Package> {
        match &self.offer()?.way {
            Way::Install(package) => Some(package),
            _ => None,
        }
    }

    // Nothing unless it's being downloaded.
    fn percent(&self) -> Option<u8> {
        let Stage::Loading { loaded, .. } = &self.state.stage else { return None };
        let percent = loaded.saturating_mul(100) / self.package()?.size.max(1);
        Some(u8::try_from(percent.min(100)).unwrap_or(100))
    }

    // Some versions of Android end the app while the person allows updates there. Then it's news once more.
    fn is_awaited(&self, cx: &App) -> bool {
        let awaited = cx.global::<Settings>().awaited_update.as_ref();
        awaited.zip(self.offer()).is_some_and(|(awaited, offer)| *awaited == offer.version.to_string())
    }

    fn face(&self, cx: &App) -> Option<Face> {
        match self.fault {
            Fault::None => {}
            Fault::Crashed => return Some(Face::Crashed),
            Fault::Reported => return Some(Face::Reported),
            Fault::NotSaved => return Some(Face::NotReported),
        }
        match &self.state.stage {
            Stage::Nothing => None,
            Stage::Available(_) => match self.state.load_problem {
                Some(problem) => Some(Face::LoadFailed(problem)),
                None => (self.state.is_news || self.is_awaited(cx)).then_some(Face::News),
            },
            Stage::Loading { .. } => Some(Face::Loading),
            Stage::Ready { .. } => match self.step {
                Step::Idle => Some(Face::Ready),
                Step::Waiting | Step::Due => Some(Face::Waiting),
                Step::Installing => Some(Face::Installing),
                Step::Refused(refusal) => Some(Face::Refused(refusal)),
                Step::Lost | Step::Again => None,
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
                open(ISSUES, cx);
                return self.set_fault(Fault::None, cx);
            }
            Deed::NoReport => return self.set_fault(Fault::None, cx),
            _ => {}
        }
        let Some(updater) = &self.updater else { return };
        match deed {
            Deed::Check => updater.check_now(),
            Deed::Update | Deed::TryAgain => self.ask_to_load(cx),
            Deed::Stop => updater.stop(),
            Deed::ShowNews | Deed::OpenDownloadPage => {
                open(self.offer().map_or(LATEST, |offer| offer.page.as_str()), cx);
            }
            Deed::ShowHow => open(UNVERIFIED, cx),
            Deed::Later => {
                updater.dismiss();
                self.await_update(None, cx);
            }
            Deed::Install => {
                self.set_step(Step::Waiting, cx);
                if !DownloadList::of(cx).read(cx).is_busy() {
                    self.install(cx);
                }
            }
            Deed::CancelInstall => self.set_step(Step::Idle, cx),
            Deed::SaveReport | Deed::SaveWithoutIds | Deed::ReportFault | Deed::NoReport => {}
        }
    }

    fn set_step(&mut self, step: Step, cx: &mut Context<Self>) {
        if self.step != step {
            self.step = step;
            cx.notify();
        }
    }

    fn card_shown(&self) {
        if let Some(updater) = &self.updater {
            updater.card_shown();
        }
    }

    fn await_update(&self, version: Option<String>, cx: &mut App) {
        if cx.global::<Settings>().awaited_update != version {
            Settings::change(|settings| settings.awaited_update = version, cx);
        }
    }

    // Everything that somebody can say no to comes before the first byte.
    fn ask_to_load(&mut self, cx: &mut Context<Self>) {
        let Some(size) = self.package().map(|package| package.size) else { return };
        if !self.may_pay && Connection::costs_money(cx) {
            let go_on = |this: &mut Self, cx: &mut Context<Self>| {
                this.may_pay = true;
                this.ask_to_load(cx);
            };
            return self.ask(COST, words::cost(size), Icon::Download, go_on, cx);
        }
        if !may_install_updates() {
            return self.ask(PERMISSION, words::permission(), Icon::Settings, Self::open_permission, cx);
        }
        self.load(cx);
    }

    fn ask(
        &self,
        (title, answer): (&'static str, &'static str),
        note: SharedString,
        icon: Icon,
        act: fn(&mut Self, &mut Context<Self>),
        cx: &mut Context<Self>,
    ) {
        let this = cx.weak_entity();
        let act = move |_: &mut Window, cx: &mut App| {
            let _ = this.update(cx, act);
        };
        let entries = vec![Entry::new(icon, answer, Rc::new(act))];
        Sheet::ask(Menu { title: Some(title.into()), note: Some(note), entries, ..Menu::default() }, cx);
    }

    fn open_permission(&mut self, cx: &mut Context<Self>) {
        self.await_update(self.offer().map(|offer| offer.version.to_string()), cx);
        let answer = ask_to_install_updates();
        self.permission = Some(cx.spawn(async move |this, cx| {
            // Without an answer, somebody asked once more.
            if let Ok(is_allowed) = answer.await {
                let _ = this.update(cx, |this, cx| this.on_permission(is_allowed, cx));
            }
        }));
    }

    fn on_permission(&mut self, is_allowed: bool, cx: &mut Context<Self>) {
        if self.permission.take().is_none() {
            return;
        }
        self.await_update(None, cx);
        if is_allowed {
            self.load(cx);
        }
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        let Some(updater) = &self.updater else { return };
        updater.load();
        if matches!(self.state.stage, Stage::Ready { .. }) {
            self.set_step(Step::Again, cx);
        }
    }

    fn go_on(&mut self, cx: &mut Context<Self>) {
        if self.step == Step::Waiting && !DownloadList::of(cx).read(cx).is_busy() {
            self.set_step(Step::Due, cx);
        }
    }

    fn install(&mut self, cx: &mut Context<Self>) {
        // As it is right now: a loaded version can be taken off GitHub again.
        let stage = self.updater.as_ref().map(|updater| updater.state().stage);
        let Some(Stage::Ready { offer, loaded: Loaded::Session(session) }) = stage else {
            return self.set_step(Step::Idle, cx);
        };
        let Way::Install(package) = &offer.way else { return };
        self.set_step(Step::Installing, cx);
        let mut steps = install_update(package, session);
        self.install = Some(cx.spawn(async move |this, cx| {
            // If it works, the system ends the app. A late answer to its question still comes here.
            while let Some(step) = steps.next().await {
                let InstallStep::Failed(refusal) = step else { continue };
                if this.update(cx, |this, cx| this.on_refusal(refusal, cx)).is_err() {
                    return;
                }
            }
        }));
    }

    fn on_refusal(&mut self, refusal: Refusal, cx: &mut Context<Self>) {
        if !matches!(self.state.stage, Stage::Ready { .. }) {
            return;
        }
        log::warn!("the update wasn't installed: {refusal:?}");
        let step = match refusal {
            Refusal::NotInFront | Refusal::Unanswered => Step::Idle,
            Refusal::Cancelled => Step::Lost,
            refusal => Step::Refused(refusal),
        };
        self.set_step(step, cx);
    }
}

fn open(address: &str, cx: &mut App) {
    let opened = Url::parse(address).map_err(Error::from).and_then(|url| Registry::SYSTEM.open(&url, None));
    if let Err(error) = opened {
        log::warn!("opening {address}: {error:#}");
        Notice::tell("There's no browser to open it in.", cx);
    }
}
