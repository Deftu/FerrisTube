mod engine;
mod eyes;
mod hearing;
mod info;
mod install_dialog;
mod parts;
mod saved;
mod views;

use std::collections::BTreeMap;
use std::io::Error as IoError;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Error, Result, ensure};
use ferristube_extension::{Info, Kind, Value};
use ferristube_player::CAN_WATCH;
use ferristube_wasm::{
    Ask, Availability, Broken, Decision, Installed, Library, Manifest, Package, Running, Shown, Slot, Status, Step,
    Trouble, Upcoming, additions, first_wish,
};
use gpui::prelude::*;
use gpui::{
    App, Context, Entity, EventEmitter, Global, Image, ImageFormat, SharedString, Subscription, Task, WeakEntity,
};
use tokio::sync::mpsc::Receiver;

use self::engine::Engine;
use self::eyes::Eyes;
pub use self::hearing::Heard;
use self::hearing::{CaptionsLoad, Told, hears_private, unnamed};
use self::info::{id_of, saved_as};
pub use self::install_dialog::InstallDialog;
pub use self::parts::{PartStyle, Source, render_parts};
pub use self::saved::{CardPlace, Corner, Preference, SavedUserExtensions, Waiting};
use self::views::Shows;
pub use self::views::{Act, CardView, MarkerView, Parts, SpotView};
use crate::backend::Backend;
use crate::backup::use_waiting;
use crate::browser::open_in_browser;
use crate::extensions::Extensions;
use crate::player::PlayerView;
use crate::secrets::Secrets;
use crate::settings::{Folders, Settings};
use crate::streamer::Streamer;

const FOLDER: &str = "extensions";
// However often they change something, the window is drawn again for all of them together after this time.
const PACE: Duration = Duration::from_millis(100);

// The extensions that people install from a file. Observe it to hear when one changes, or shows something else.
pub struct UserExtensions {
    backend: Backend,
    library: Library,
    engine: Engine,
    all: Vec<UserExtension>,
    broken: Vec<Broken>,
    // Whether `all` has been read from disk.
    is_listed: bool,
    starts: usize,
    player: Option<WeakEntity<PlayerView>>,
    captions: CaptionsLoad,
    eyes: Eyes,
    // While the window that installs one is open, which no page behind it may take the keys from.
    pub is_asking: bool,
    // The next time that everything they show is drawn.
    redraw: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

pub struct UserExtension {
    pub id: SharedString,
    pub manifest: Manifest,
    pub info: &'static Info,
    pub name: SharedString,
    pub icon: Arc<Image>,
    pub licenses: Rc<[(SharedString, SharedString)]>,
    pub is_on: bool,
    // Why FerrisTube turned it off, or why it doesn't start.
    pub trouble: Option<SharedString>,
    // While its files change.
    pub is_busy: bool,
    pub shows: Shows,
    // The last time that it was started. An earlier one can still compile, maybe with an older version.
    start: usize,
    runs: Option<Runs>,
}

struct Runs {
    running: Running,
    choices: Choices,
    told: Option<Told>,
    _shown: Task<()>,
    _asks: Task<()>,
    _wanted: Option<Task<()>>,
}

// The options that it was last given.
#[derive(Clone, Default, PartialEq)]
struct Choices {
    options: BTreeMap<String, Value>,
    secrets: BTreeMap<String, String>,
}

// What a file would do, for the person to agree to.
pub struct Offer {
    pub package: Package,
    pub step: Step,
}

pub enum UserExtensionEvent {
    Notice(SharedString),
    // A press on something that leads to a time in the video.
    GoTo(f64),
    // What an extension wants the player to do.
    Asked(Ask),
}

// Whether extensions have a say in what plays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Deciders {
    Nobody,
    // One of them can't answer yet, or it isn't known what is installed.
    Starting,
    Ready,
}

#[derive(Clone, Copy, Debug)]
pub enum ExtensionDeed {
    Place(CardPlace),
    Fade(bool),
    TurnOff,
    Settings,
}

struct Shared(Entity<UserExtensions>);

impl Global for Shared {}

impl EventEmitter<UserExtensionEvent> for UserExtensions {}

impl UserExtensions {
    pub fn start(cx: &mut App) {
        let folder = cx.global::<Folders>().settings.with_file_name(FOLDER);
        let extensions = cx.new(|cx| {
            let backend = cx.global::<Backend>().clone();
            let subscriptions = vec![
                cx.observe_global::<Extensions>(|this: &mut Self, cx| this.pass_choices(cx)),
                cx.observe_global::<Secrets>(|this, cx| this.pass_choices(cx)),
                // It can cover a private video that one hears of.
                cx.observe_global::<Streamer>(|this, cx| this.hear_player(cx)),
            ];
            let this = Self {
                library: Library::new(folder),
                engine: Engine::new(backend.runtime.clone()),
                backend,
                all: Vec::new(),
                broken: Vec::new(),
                is_listed: false,
                starts: 0,
                player: None,
                captions: CaptionsLoad::default(),
                eyes: Eyes::default(),
                is_asking: false,
                redraw: None,
                _subscriptions: subscriptions,
            };
            this.load(cx);
            this
        });
        cx.set_global(Shared(extensions));
        cx.on_app_quit(|cx| {
            Self::of(cx).update(cx, |this, _| this.stop_all());
            async {}
        })
        .detach();
    }

    pub fn of(cx: &App) -> Entity<Self> {
        cx.global::<Shared>().0.clone()
    }

    pub fn get(cx: &App) -> &Self {
        cx.global::<Shared>().0.read(cx)
    }

    pub fn all(&self) -> &[UserExtension] {
        &self.all
    }

    // The ones whose files can't be used any more.
    pub fn broken(&self) -> &[Broken] {
        &self.broken
    }

    pub fn find(&self, id: &str) -> Option<&UserExtension> {
        self.all.iter().find(|extension| extension.id == id)
    }

    fn find_mut(&mut self, id: &str) -> Option<&mut UserExtension> {
        self.all.iter_mut().find(|extension| extension.id == id)
    }

    fn load(&self, cx: &Context<Self>) {
        let library = self.library.clone();
        let listed = self.backend.run_blocking(move || library.list());
        cx.spawn(async move |this, cx| {
            let listed = listed.await;
            let _ = this.update(cx, |this, cx| {
                match listed {
                    Ok(listed) => this.show_installed(listed, cx),
                    Err(error) => log::error!("the installed extensions weren't found: {error:#}"),
                }
                this.is_listed = true;
                this.pass_additions();
            });
        })
        .detach();
    }

    fn show_installed(&mut self, listed: Vec<Result<Installed, Broken>>, cx: &mut Context<Self>) {
        for one in listed {
            match one {
                Ok(installed) => self.adopt(&installed, cx),
                Err(broken) => {
                    log::warn!("the extension {} can't be used: {}", broken.id, broken.reason);
                    self.broken.push(broken);
                }
            }
        }
        self.forget_gone(cx);
        cx.notify();
    }

    // Options and keys of extensions that aren't here any more. The next one with the same id must not get them.
    fn forget_gone(&self, cx: &mut Context<Self>) {
        let is_here = |id: &str| self.find(id).is_some() || self.broken.iter().any(|broken| broken.id == id);
        let saved = cx.global::<Settings>().extensions.keys();
        let gone: Vec<_> = saved.filter(|saved| id_of(saved).is_some_and(|id| !is_here(id))).cloned().collect();
        if gone.is_empty() {
            return;
        }
        for saved in gone {
            self.keep(Secrets::eraser(&saved, &[], cx));
            Secrets::forget(&saved, cx);
            cx.global_mut::<Settings>().extensions.remove(&saved);
        }
        cx.global::<Settings>().save(cx);
    }

    // Takes the place of an older version.
    fn adopt(&mut self, installed: &Installed, cx: &mut Context<Self>) {
        let extension = UserExtension::new(installed);
        extension.icon.claim_asset(cx);
        use_waiting(&extension, cx);
        for option in extension.info.options.iter().filter(|option| matches!(option.kind, Kind::Secret { .. })) {
            Secrets::load(extension.info.id, option.id, cx);
        }
        let (id, is_on) = (extension.id.clone(), extension.is_on);
        self.broken.retain(|broken| id != broken.id);
        self.forget(&id, cx);
        self.all.push(extension);
        self.all.sort_by_cached_key(|extension| extension.name.to_lowercase());
        if is_on {
            self.run(&id, cx);
        }
        self.pass_additions();
        cx.notify();
    }

    // To the request for each video from now on. Whenever one comes or goes.
    fn pass_additions(&self) {
        // Half of them would count as all.
        if !self.is_listed {
            return;
        }
        let working = self.all.iter().filter(|extension| extension.is_on && extension.trouble.is_none());
        let wanting = working.map(|extension| (&*extension.name, &extension.manifest.permissions));
        self.backend.youtube.set_additions(additions(wanting));
    }

    fn forget(&mut self, id: &str, cx: &mut App) {
        if let Some(place) = self.all.iter().position(|extension| extension.id == id) {
            let mut extension = self.all.remove(place);
            extension.shows.clear(cx);
            extension.icon.release_asset(cx);
        }
    }

    fn run(&mut self, id: &SharedString, cx: &mut Context<Self>) {
        self.starts += 1;
        let start = self.starts;
        let Some(extension) = self.find_mut(id) else { return };
        extension.trouble = None;
        extension.start = start;
        let choices = extension.choices(cx);
        let (library, engine, id) = (self.library.clone(), self.engine.clone(), id.clone());
        let started = self.backend.run_blocking({
            let (id, choices) = (id.clone(), choices.clone());
            move || engine.host()?.start(&library.find(&id)?, &choices.options, &choices.secrets)
        });
        cx.spawn(async move |this, cx| {
            let started = started.await;
            let _ = this.update(cx, |this, cx| match started {
                Ok(started) => this.on_started(&id, start, started, choices, cx),
                Err(error) => {
                    log::error!("the extension {id} doesn't start: {error:#}");
                    if let Some(extension) = this.find_mut(&id) {
                        extension.trouble = Some("It can't be started. Install it again.".into());
                    }
                    this.pass_additions();
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn on_started(
        &mut self,
        id: &SharedString,
        start: usize,
        (running, mut asks): (Running, Receiver<Ask>),
        choices: Choices,
        cx: &mut Context<Self>,
    ) {
        // It can have been turned off or removed meanwhile.
        let Some(extension) = self.find_mut(id).filter(|extension| extension.is_on && extension.start == start) else {
            return self.stop(running);
        };
        let mut shown = running.shown();
        let (shows, wants) = (id.clone(), id.clone());
        let shown = cx.spawn(async move |this, cx| {
            loop {
                let now = shown.borrow_and_update().clone();
                if this.update(cx, |this, cx| this.show(&shows, now, cx)).is_err() {
                    break;
                }
                if shown.changed().await.is_err() {
                    break;
                }
                cx.background_executor().timer(PACE).await;
            }
        });
        let asks = cx.spawn(async move |this, cx| {
            while let Some(ask) = asks.recv().await {
                let done = this.update(cx, |this, cx| match ask {
                    Ask::Captions => this.load_captions(&wants, cx),
                    // It needs a permission that nothing can have yet.
                    Ask::RefreshPages => {}
                    ask => cx.emit(UserExtensionEvent::Asked(ask)),
                });
                if done.is_err() {
                    break;
                }
            }
        });
        let wanted = extension.manifest.permissions.picture.then(|| {
            if !CAN_WATCH {
                running.set_availability(Availability::Unsupported);
            }
            let mut wanted = running.wanted();
            cx.spawn(async move |this, cx| {
                while wanted.changed().await.is_ok() {
                    if this.update(cx, |this, cx| this.hear_player(cx)).is_err() {
                        break;
                    }
                }
            })
        });
        extension.runs = Some(Runs { running, choices, told: None, _shown: shown, _asks: asks, _wanted: wanted });
        // They can have changed while it started.
        self.pass_choices(cx);
        self.hear_player(cx);
        cx.notify();
    }

    fn show(&mut self, id: &str, shown: Shown, cx: &mut Context<Self>) {
        let Some(extension) = self.find_mut(id) else { return };
        if let Status::Off(trouble) = shown.status {
            self.on_trouble(id, trouble, cx);
            return;
        }
        if extension.shows.update(shown, cx) {
            self.redraw_soon(cx);
        }
    }

    fn redraw_soon(&mut self, cx: &Context<Self>) {
        if self.redraw.is_none() {
            self.redraw = Some(cx.spawn(async move |this, cx| {
                let _ = this.update(cx, |_, cx| cx.notify());
                cx.background_executor().timer(PACE).await;
                let _ = this.update(cx, |this, cx| {
                    this.redraw = None;
                    // For what came in the meantime.
                    cx.notify();
                });
            }));
        }
    }

    // It failed too often, and stays off until the person turns it on again.
    fn on_trouble(&mut self, id: &str, trouble: Trouble, cx: &mut Context<Self>) {
        let Some(extension) = self.find_mut(id) else { return };
        let text = trouble.to_string();
        extension.is_on = false;
        extension.trouble = Some(text.clone().into());
        extension.shows.clear(cx);
        let name = extension.name.clone();
        let runs = extension.runs.take();
        self.pass_additions();
        cx.emit(UserExtensionEvent::Notice(format!("{name} was turned off. {text}").into()));
        cx.notify();
        let (library, id) = (self.library.clone(), id.to_owned());
        self.keep(move || {
            if let Some(runs) = runs {
                runs.running.stop();
            }
            library.switch(&id, false, Some(text))
        });
    }

    fn stop(&self, running: Running) {
        self.keep(move || {
            running.stop();
            Ok(())
        });
    }

    fn stop_all(&mut self) {
        let running: Vec<_> = self.all.iter_mut().filter_map(|extension| extension.runs.take()).collect();
        for runs in running {
            self.stop(runs.running);
        }
    }

    // The app waits for it before it closes.
    fn keep(&self, work: impl FnOnce() -> Result<()> + Send + 'static) {
        self.backend.forget(self.backend.run_blocking(work));
    }

    // One thing after the other for each extension, because all of them change its files.
    fn change(
        &mut self,
        id: &SharedString,
        work: impl FnOnce(&Library) -> Result<()> + Send + 'static,
        then: impl FnOnce(&mut Self, Result<()>, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        let library = self.library.clone();
        let mut running = None;
        if let Some(extension) = self.find_mut(id) {
            if extension.is_busy {
                return;
            }
            extension.is_busy = true;
            extension.shows.clear(cx);
            running = extension.runs.take();
        }
        let done = self.backend.run_blocking(move || {
            if let Some(runs) = running {
                runs.running.stop();
            }
            work(&library)
        });
        let id = id.clone();
        cx.spawn(async move |this, cx| {
            let done = done.await;
            let _ = this.update(cx, |this, cx| {
                if let Some(extension) = this.find_mut(&id) {
                    extension.is_busy = false;
                }
                then(this, done, cx);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub fn turn(&mut self, id: &SharedString, is_on: bool, cx: &mut Context<Self>) {
        let Some(extension) = self.find_mut(id).filter(|extension| !extension.is_busy) else { return };
        extension.is_on = is_on;
        extension.trouble = None;
        self.pass_additions();
        let (known, switched) = (id.to_string(), id.clone());
        self.change(
            id,
            move |library| library.switch(&known, is_on, None),
            move |this, done, cx| {
                if let Err(error) = done {
                    log::error!("the switch of {switched} isn't saved: {error:#}");
                    let text = "FerrisTube couldn't save that. It counts until you close the app.";
                    cx.emit(UserExtensionEvent::Notice(text.into()));
                }
                if is_on {
                    this.run(&switched, cx);
                }
            },
            cx,
        );
    }

    // With everything it has kept.
    pub fn remove(&mut self, id: &SharedString, cx: &mut Context<Self>) {
        let (known, removed) = (id.to_string(), id.clone());
        let saved = saved_as(id);
        let secrets = self.find(id).map(|extension| extension.manifest.secrets().map(str::to_owned).collect());
        let secrets: Vec<_> = secrets
            .or_else(|| Some(self.broken.iter().find(|broken| *id == broken.id)?.secrets.clone()))
            .unwrap_or_default();
        let erase = Secrets::eraser(&saved, &secrets, cx);
        self.change(
            id,
            move |library| {
                erase()?;
                library.remove(&known)
            },
            move |this, done, cx| {
                if let Err(error) = done {
                    log::error!("{removed} isn't removed: {error:#}");
                    let text = "The extension couldn't be removed. Restart FerrisTube and try again.";
                    cx.emit(UserExtensionEvent::Notice(text.into()));
                    if this.find(&removed).is_some_and(|extension| extension.is_on) {
                        this.run(&removed, cx);
                    }
                    return;
                }
                this.broken.retain(|broken| removed != broken.id);
                this.forget(&removed, cx);
                this.pass_additions();
                Secrets::forget(&saved, cx);
                let settings = cx.global_mut::<Settings>();
                settings.user_extensions.each.remove(removed.as_ref());
                settings.extensions.remove(&saved);
                cx.global::<Settings>().save(cx);
            },
            cx,
        );
    }

    // Reads the file once, and never again: what was checked is what gets installed.
    pub fn check(&self, path: PathBuf) -> impl Future<Output = Result<Offer>> + use<> {
        let (library, engine) = (self.library.clone(), self.engine.clone());
        self.backend.run_blocking(move || {
            let package = Package::open(&path)?;
            let permissions = &package.manifest.permissions;
            ensure!(!permissions.pages, "it needs a newer FerrisTube");
            engine.host()?.check(&package)?;
            let step = library.step(&package);
            Ok(Offer { package, step })
        })
    }

    // Whether it hears of private videos today, and shouldn't after this one is installed: who agreed to that knew
    // neither the new sites nor the new author.
    fn stops_hearing(&self, package: &Package, cx: &App) -> bool {
        let new = &package.manifest;
        let is_same = self.find(&new.id).is_some_and(|old| {
            old.manifest.author == new.author && new.permissions.beyond(&old.manifest.permissions).sites.is_empty()
        });
        !is_same && Self::preference(&new.id, cx).hears_private
    }

    // Only after the person has agreed. An older version runs until then.
    pub fn install(&mut self, package: Package, cx: &mut Context<Self>) {
        let id = SharedString::from(package.manifest.id.clone());
        let name = package.manifest.name.clone();
        let stops_hearing = self.stops_hearing(&package, cx);
        let saved = saved_as(&id);
        let is_known = self.find(&id).is_some() || self.broken.iter().any(|broken| id == broken.id);
        // Of one with the same id that was here before.
        let erase = Secrets::eraser(&saved, &[], cx);
        self.change(
            &id.clone(),
            move |library| {
                if !library.has_files_of(&package.manifest.id) {
                    erase()?;
                }
                library.install(package).map(drop)
            },
            move |this, done, cx| {
                if done.is_ok() && !is_known {
                    Secrets::forget(&saved, cx);
                    cx.global_mut::<Settings>().extensions.remove(&saved);
                    cx.global::<Settings>().save(cx);
                }
                if done.is_ok() && stops_hearing {
                    let forbid = |preference: &mut Preference| {
                        (preference.hears_private, preference.sees_private) = (false, false);
                    };
                    this.prefer(&id, forbid, cx);
                }
                let library = this.library.clone();
                let known = id.to_string();
                let found = this.backend.run_blocking(move || library.find(&known));
                let text = match &done {
                    Ok(()) => format!("{name} is installed"),
                    Err(error) => {
                        log::error!("{id} isn't installed: {error:#}");
                        format!("{name} couldn't be installed. Check that your disk has room, and try again.")
                    }
                };
                cx.emit(UserExtensionEvent::Notice(text.into()));
                // After a failure, the old version is still whole and goes on.
                cx.spawn(async move |this, cx| {
                    let found = found.await;
                    let _ = this.update(cx, |this, cx| match found {
                        Ok(installed) => this.adopt(&installed, cx),
                        Err(error) if done.is_ok() => log::error!("{id} is gone after its installation: {error:#}"),
                        Err(_) => {}
                    });
                })
                .detach();
            },
            cx,
        );
    }

    fn pass_choices(&mut self, cx: &mut Context<Self>) {
        for extension in &mut self.all {
            let Some(old) = extension.runs.as_ref().map(|runs| &runs.choices) else { continue };
            let choices = extension.choices(cx);
            if *old != choices
                && let Some(runs) = &mut extension.runs
            {
                runs.running.set_settings(&choices.options, &choices.secrets);
                runs.choices = choices;
            }
        }
    }

    pub fn deciders(&self) -> Deciders {
        let mut all = self.all.iter().filter(|extension| extension.is_on && extension.manifest.permissions.control);
        let mut has_any = false;
        let is_starting = all.any(|extension| {
            has_any = true;
            match &extension.runs {
                Some(runs) => runs.running.is_starting(),
                None => extension.trouble.is_none(),
            }
        });
        if is_starting || !self.is_listed {
            Deciders::Starting
        } else if has_any {
            Deciders::Ready
        } else {
            Deciders::Nobody
        }
    }

    // Asks everyone who has a say. Whoever may not know of this video isn't told which one it is.
    pub fn before_play(
        &self,
        upcoming: &Upcoming,
        is_public: bool,
        cx: &App,
    ) -> impl Future<Output = Decision> + use<> {
        let deciding = self.all.iter().filter(|extension| extension.manifest.permissions.control);
        let asked = deciding.filter_map(|extension| {
            let may_know = is_public || hears_private(&extension.id, cx);
            let upcoming = if may_know { upcoming.clone() } else { unnamed(upcoming) };
            Some(extension.runs.as_ref()?.running.before_play(upcoming))
        });
        first_wish(asked.collect())
    }

    pub fn preference(id: &str, cx: &App) -> Preference {
        cx.global::<Settings>().user_extensions.each.get(id).copied().unwrap_or_default()
    }

    pub fn prefer(&mut self, id: &str, change: impl FnOnce(&mut Preference), cx: &mut Context<Self>) {
        change(cx.global_mut::<Settings>().user_extensions.each.entry(id.to_owned()).or_default());
        cx.global::<Settings>().save(cx);
        // Whether it hears of private videos can be new. The player itself may be asking for this, and can't be read
        // until it's done.
        let this = cx.weak_entity();
        cx.defer(move |cx| {
            let _ = this.update(cx, |this, cx| this.hear_player(cx));
        });
        cx.notify();
    }

    pub fn toggle_on_video(&mut self, cx: &mut Context<Self>) {
        let saved = &mut cx.global_mut::<Settings>().user_extensions;
        saved.hides_on_video = !saved.hides_on_video;
        cx.global::<Settings>().save(cx);
        cx.notify();
    }

    pub fn is_on_video(cx: &App) -> bool {
        !cx.global::<Settings>().user_extensions.hides_on_video
    }

    // Whether any has something to show, wherever that is.
    pub fn has_anything(&self) -> bool {
        self.all.iter().any(UserExtension::has_anything)
    }

    pub fn has_beside(&self, cx: &App) -> bool {
        self.all.iter().any(|extension| extension.cards_in(CardPlace::Beside, cx).next().is_some())
    }

    pub fn markers(&self) -> impl Iterator<Item = &MarkerView> {
        self.all.iter().filter(|extension| !extension.is_quiet()).flat_map(|extension| extension.shows.markers.iter())
    }

    pub fn act(&mut self, source: &Source, act: &Act, cx: &mut Context<Self>) {
        match act {
            Act::Tell(text) => {
                if let Some(runs) = self.find(&source.extension).and_then(|extension| extension.runs.as_ref()) {
                    runs.running.press(&source.id, text);
                }
            }
            Act::GoTo(time) => cx.emit(UserExtensionEvent::GoTo(*time)),
            Act::Open { address, .. } => open_in_browser(address, cx),
        }
    }

    // What the menu of a card offers.
    pub fn carry_out(&mut self, id: &SharedString, deed: ExtensionDeed, cx: &mut Context<Self>) {
        match deed {
            ExtensionDeed::Place(place) => self.prefer(id, |preference| preference.place = Some(place), cx),
            ExtensionDeed::Fade(fades) => self.prefer(id, |preference| preference.fades = fades, cx),
            ExtensionDeed::TurnOff => self.turn(id, false, cx),
            ExtensionDeed::Settings => {}
        }
    }

    pub fn log(&self, id: &str) -> Vec<String> {
        let runs = self.find(id).and_then(|extension| extension.runs.as_ref());
        runs.map(|runs| runs.running.log()).unwrap_or_default()
    }
}

impl UserExtension {
    fn new(installed: &Installed) -> Self {
        let manifest = installed.package.manifest.clone();
        let licenses = installed.package.licenses.iter();
        Self {
            id: manifest.id.clone().into(),
            info: info::info(&manifest),
            name: manifest.name.clone().into(),
            icon: Arc::new(Image::from_bytes(ImageFormat::Png, installed.package.icon.to_vec())),
            licenses: licenses.map(|(name, text)| (name.clone().into(), text.clone().into())).collect(),
            is_on: installed.is_on,
            trouble: installed.trouble.clone().map(Into::into),
            is_busy: false,
            shows: Shows::default(),
            start: 0,
            runs: None,
            manifest,
        }
    }

    fn choices(&self, cx: &App) -> Choices {
        let saved = cx.global::<Settings>().extensions.get(self.info.id);
        let secrets = self.info.options.iter().filter(|option| matches!(option.kind, Kind::Secret { .. }));
        let secrets = secrets.filter_map(|option| {
            Some((option.id.to_owned(), cx.global::<Secrets>().get(self.info.id, option.id)?.to_string()))
        });
        Choices {
            options: saved.map(|choices| choices.options.values().clone()).unwrap_or_default(),
            secrets: secrets.collect(),
        }
    }

    pub fn has_slot(&self, slot: Slot) -> bool {
        self.manifest.permissions.slots.contains(&slot)
    }

    // Where its cards can go.
    pub fn places(&self) -> impl Iterator<Item = CardPlace> {
        self.manifest.permissions.slots.iter().filter_map(|slot| match slot {
            Slot::Video => Some(CardPlace::Video),
            Slot::Beside => Some(CardPlace::Beside),
            Slot::Bar => None,
        })
    }

    // Nothing until the person has moved its cards.
    fn chosen_place(&self, cx: &App) -> Option<CardPlace> {
        let chosen = UserExtensions::preference(&self.id, cx).place;
        // An update can have given one up.
        chosen.filter(|place| *place == CardPlace::Hidden || self.places().any(|known| known == *place))
    }

    // Of the cards without a place of their own.
    pub fn place(&self, cx: &App) -> CardPlace {
        self.chosen_place(cx).or_else(|| self.places().next()).unwrap_or(CardPlace::Hidden)
    }

    pub fn cards_in(&self, place: CardPlace, cx: &App) -> impl Iterator<Item = (&CardView, &Parts)> {
        let is_there = !self.shows.cards.is_empty() && !self.is_quiet();
        let (chosen, usual) = (self.chosen_place(cx), self.place(cx));
        let is_here = move |card: &CardView| chosen.or(card.place).unwrap_or(usual) == place;
        self.shows.cards.iter().filter(move |card| is_there && is_here(card)).filter_map(move |card| {
            let look = if place == CardPlace::Video { &card.corner } else { &card.beside };
            look.as_ref().map(|parts| (&**card, parts))
        })
    }

    pub fn has_anything(&self) -> bool {
        !self.is_quiet() && (!self.shows.cards.is_empty() || !self.shows.spots.is_empty())
    }

    pub fn spots(&self) -> &[SpotView] {
        if self.is_quiet() { &[] } else { &self.shows.spots }
    }

    // It knows what plays, but not this. What it showed for the last video would stay, or give this one away.
    fn is_quiet(&self) -> bool {
        self.manifest.permissions.playing && self.runs.as_ref().is_none_or(|runs| runs.told.is_none())
    }
}

// Why a file can't be installed, in a sentence.
fn explain(error: &Error) -> String {
    if error.chain().any(|cause| cause.is::<IoError>()) {
        return "The file can't be opened.".into();
    }
    // What is wrong with the code goes on for lines.
    let mut reason = error.to_string();
    if let Some(first) = reason.get(..1) {
        let first = first.to_uppercase();
        reason.replace_range(..1, &first);
    }
    if !reason.ends_with('.') {
        reason.push('.');
    }
    reason
}
