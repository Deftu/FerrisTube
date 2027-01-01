mod cards;
mod engine;
mod hearing;
mod info;
mod install_sheet;
mod library;
mod marks;
mod saved;
mod views;

use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use ferristube_backend::Backend;
use ferristube_extension::{Info, Value};
use ferristube_links_sys::Registry;
use ferristube_wasm::{
    Ask, Availability, Broken, Decision, Installed, Library, Manifest, Running, Shown, Slot, Status, Trouble, Upcoming,
    additions, first_wish,
};
use gpui::prelude::*;
use gpui::{
    App, Context, Entity, EventEmitter, Global, Image, ImageFormat, SharedString, Subscription, Task, WeakEntity,
};
use tokio::sync::mpsc::Receiver;
use url::Url;

pub use self::cards::Cards;
use self::engine::Engine;
pub use self::hearing::Heard;
use self::hearing::{CaptionsLoad, Told, hears_private, unnamed};
use self::info::id_of;
pub use self::install_sheet::InstallSheet;
pub use self::library::{Offer, explain};
pub use self::marks::render_marks;
pub use self::saved::{Preference, SavedUserExtensions};
use self::views::Shows;
pub use self::views::{Act, CardView, MarkerView, PartView, Parts, RowView};
use crate::Phone;
use crate::player::Player;
use crate::settings::Settings;
use crate::tools::Tools;

const FOLDER: &str = "extensions";
// However often they change something, the app is drawn again for all of them together after this time.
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
    player: Option<WeakEntity<Player>>,
    captions: CaptionsLoad,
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
    options: BTreeMap<String, Value>,
    told: Option<Told>,
    _shown: Task<()>,
    _asks: Task<()>,
}

// What a press comes from.
#[derive(Clone)]
pub struct Source {
    pub extension: SharedString,
    // Of the card.
    pub id: SharedString,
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

struct Shared(Entity<UserExtensions>);

impl Global for Shared {}

impl EventEmitter<UserExtensionEvent> for UserExtensions {}

impl UserExtensions {
    pub fn start(cx: &mut App) {
        let folder = cx.global::<Phone>().folders.files.join(FOLDER);
        let extensions = cx.new(|cx| {
            let backend = cx.global::<Backend>().clone();
            let subscriptions = vec![cx.observe_global::<Tools>(|this: &mut Self, cx| this.pass_options(cx))];
            // Most people have none, and no video may wait for a list that will be empty.
            let has_none = folder.read_dir().map_or(true, |mut found| found.next().is_none());
            let this = Self {
                library: Library::new(folder),
                engine: Engine::new(backend.runtime.clone()),
                backend,
                all: Vec::new(),
                broken: Vec::new(),
                is_listed: has_none,
                starts: 0,
                player: None,
                captions: CaptionsLoad::default(),
                redraw: None,
                _subscriptions: subscriptions,
            };
            if has_none {
                this.pass_additions();
            } else {
                this.load(cx);
            }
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

    // Options of extensions that aren't here any more. The next one with the same id must not get them.
    fn forget_gone(&self, cx: &mut Context<Self>) {
        let is_here = |id: &str| self.find(id).is_some() || self.broken.iter().any(|broken| broken.id == id);
        let saved = cx.global::<Settings>().extensions.keys();
        let gone: Vec<_> = saved.filter(|saved| id_of(saved).is_some_and(|id| !is_here(id))).cloned().collect();
        if !gone.is_empty() {
            Settings::change(|settings| settings.extensions.retain(|saved, _| !gone.contains(saved)), cx);
        }
    }

    // Takes the place of an older version.
    fn adopt(&mut self, installed: &Installed, cx: &mut Context<Self>) {
        let extension = UserExtension::new(installed);
        extension.icon.claim_asset(cx);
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
        let options = extension.options(cx);
        let (library, engine, id) = (self.library.clone(), self.engine.clone(), id.clone());
        let started = self.backend.run_blocking({
            let (id, options) = (id.clone(), options.clone());
            move || engine.host()?.start(&library.find(&id)?, &options, &BTreeMap::new())
        });
        cx.spawn(async move |this, cx| {
            let started = started.await;
            let _ = this.update(cx, |this, cx| match started {
                Ok(started) => this.on_started(&id, start, started, options, cx),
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
        options: BTreeMap<String, Value>,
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
        if extension.manifest.permissions.picture {
            running.set_availability(Availability::Unsupported);
        }
        extension.runs = Some(Runs { running, options, told: None, _shown: shown, _asks: asks });
        // They can have changed while it started.
        self.pass_options(cx);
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

    fn pass_options(&mut self, cx: &mut Context<Self>) {
        for extension in &mut self.all {
            let options = extension.options(cx);
            if let Some(runs) = extension.runs.as_mut().filter(|runs| runs.options != options) {
                runs.running.set_settings(&options, &BTreeMap::new());
                runs.options = options;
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
        Settings::change(|settings| change(settings.user_extensions.each.entry(id.to_owned()).or_default()), cx);
        // Whether it hears of private videos can be new. The player itself may be asking for this, and can't be read
        // until it's done.
        let this = cx.weak_entity();
        cx.defer(move |cx| {
            let _ = this.update(cx, |this, cx| this.hear_player(cx));
        });
        cx.notify();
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
            Act::Open { address, .. } => {
                let opened = Url::parse(address).map_err(Into::into).and_then(|url| Registry::SYSTEM.open(&url, None));
                if let Err(error) = opened {
                    log::warn!("the link of an extension doesn't open: {error:#}");
                    cx.emit(UserExtensionEvent::Notice("There's no browser to open it in.".into()));
                }
            }
        }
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

    fn options(&self, cx: &App) -> BTreeMap<String, Value> {
        let saved = cx.global::<Settings>().extensions.get(self.info.id);
        saved.map(|choices| choices.options.values().clone()).unwrap_or_default()
    }

    // All of them show below the video, also those that are meant for a corner of it.
    pub fn cards(&self, cx: &App) -> impl Iterator<Item = (&CardView, &Parts)> {
        let is_there =
            !self.shows.cards.is_empty() && !self.is_quiet() && !UserExtensions::preference(&self.id, cx).is_hidden;
        self.shows.cards.iter().filter(move |_| is_there).map(|card| (&**card, &card.parts))
    }

    // It knows what plays, but not this. What it showed for the last video would stay, or give this one away.
    fn is_quiet(&self) -> bool {
        self.manifest.permissions.playing && self.runs.as_ref().is_none_or(|runs| runs.told.is_none())
    }
}

// What it can do on a computer and not here, for the person to know before they install it.
pub fn lacks(manifest: &Manifest) -> Vec<&'static str> {
    let permissions = &manifest.permissions;
    let known = [
        (permissions.picture, "It can't see the picture of the video on a phone yet."),
        (permissions.slots.contains(&Slot::Video), "Nothing shows on the video itself. Its cards are below."),
        (manifest.secrets().next().is_some(), "It has an option for a key. Keys can't be saved on a phone yet."),
    ];
    known.into_iter().filter(|(is_so, _)| *is_so).map(|(_, words)| words).collect()
}
