mod apply;
mod channel;
mod file;
mod installed;
mod kept;
mod subscribe;
mod view;
mod wanted;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use directories::UserDirs;
use ferristube_extension::Info;
use ferristube_gpui_sys::SYSTEM;
use gpui::prelude::*;
use gpui::{
    App, Context, Entity, EventEmitter, FocusHandle, Global, PathPromptOptions, ScrollHandle, SharedString,
    Subscription, Task, Window, point, px,
};
use log::Level;

use self::apply::apply;
use self::channel::Channel;
use self::file::{Opened, file_name, keep_settings, save};
pub use self::installed::use_waiting;
use self::installed::{Installed, describe_missing};
use self::kept::Kept;
use self::wanted::Wanted;
use crate::backend::{Backend, unless_offline};
use crate::extensions::Extensions;
use crate::motion::Presence;
use crate::navigation::PageEvent;
use crate::settings::{Folders, Settings};
use crate::text_input::{Edited, TextInput};
use crate::user_extensions::UserExtensions;

const CANT_ASK_WHERE: &str =
    SYSTEM.words("Windows couldn't ask where to save it.", "Your system couldn't ask where to save it.");
const CANT_ASK_WHICH: &str =
    SYSTEM.words("Windows couldn't ask for the file. Try again.", "Your system couldn't ask for the file. Try again.");

struct Shared(Entity<Backups>);

impl Global for Shared {}

// Settings that were restored. The player has some of its own.
pub struct SettingsRestored;

// Saves and restores backups, and shows the dialogs for it. Lives as long as the window, so that subscribing
// goes on while other pages are open.
pub struct Backups {
    backend: Backend,
    presence: Presence,
    step: Step,
    // Channels from a file, until all of them are subscribed to.
    wanted: Option<Wanted>,
    filter: Entity<TextInput>,
    stops: Stops,
    scroll: ScrollHandle,
    // Set until the first frame of a step.
    is_new: bool,
    // What gets the keys back.
    back: Option<FocusHandle>,
    _filter: Subscription,
}

enum Step {
    None,
    Save(SaveStep),
    Problem(&'static str),
    Restore(RestoreStep),
    // Some extensions of the backup aren't installed.
    Restored(RestoredStep),
    Channels,
}

struct SaveStep {
    has_settings: bool,
    has_subscriptions: bool,
    problem: Option<&'static str>,
    work: Option<Task<()>>,
}

struct RestoreStep {
    opened: Arc<Opened>,
    has_settings: bool,
    has_subscriptions: bool,
    // About the settings, compared with today's.
    changed: usize,
    left_out: usize,
    problem: Option<&'static str>,
    work: Option<Task<()>>,
}

struct RestoredStep {
    missing: SharedString,
    // The channels that come next, and how many lines of the file weren't one.
    channels: Option<(Vec<Channel>, usize)>,
}

struct Stops {
    settings: FocusHandle,
    subscriptions: FocusHandle,
    tick: FocusHandle,
    list: FocusHandle,
    second: FocusHandle,
    close: FocusHandle,
    confirm: FocusHandle,
}

impl EventEmitter<PageEvent> for Backups {}
impl EventEmitter<SettingsRestored> for Backups {}

impl Backups {
    pub fn start(cx: &mut App) -> Entity<Self> {
        let this = cx.new(Self::new);
        cx.set_global(Shared(this.clone()));
        this
    }

    pub fn of(cx: &App) -> Entity<Self> {
        cx.global::<Shared>().0.clone()
    }

    fn new(cx: &mut Context<Self>) -> Self {
        let filter = cx.new(|cx| TextInput::new("Filter by name", cx));
        let edits = cx.subscribe(&filter, |this, filter, _: &Edited, cx| {
            if let Some(wanted) = &mut this.wanted {
                wanted.filter(filter.read(cx).text());
            }
            cx.notify();
        });
        Self {
            backend: cx.global::<Backend>().clone(),
            presence: Presence::hidden(),
            step: Step::None,
            wanted: None,
            filter,
            stops: Stops {
                settings: cx.focus_handle(),
                subscriptions: cx.focus_handle(),
                tick: cx.focus_handle(),
                list: cx.focus_handle(),
                second: cx.focus_handle(),
                close: cx.focus_handle(),
                confirm: cx.focus_handle(),
            },
            scroll: ScrollHandle::new(),
            is_new: false,
            back: None,
            _filter: edits,
        }
    }

    pub fn is_open(&self) -> bool {
        self.presence.is_shown()
    }

    fn show(&mut self, step: Step, cx: &mut Context<Self>) {
        self.step = step;
        self.scroll.set_offset(point(px(0.0), px(0.0)));
        self.presence.set(true);
        self.is_new = true;
        cx.notify();
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.presence.set(false);
        self.is_new = false;
        // Whatever was still loading for it stops here. Subscribing goes on.
        match &mut self.step {
            Step::Save(step) => step.work = None,
            Step::Restore(step) => step.work = None,
            // They stay in the settings, to go on from there.
            Step::Restored(step) => {
                if let Some((channels, left_out)) = step.channels.take() {
                    self.wanted = Some(Wanted::new(channels, left_out));
                }
            }
            Step::Channels if self.wanted.as_ref().is_some_and(Wanted::is_over) => self.wanted = None,
            _ => {}
        }
        if let Some(back) = self.back.take() {
            window.focus(&back, cx);
        }
        cx.notify();
    }

    fn is_signed_in(&self) -> bool {
        self.backend.youtube.account().is_signed_in()
    }

    pub fn ask_to_save(&mut self, cx: &mut Context<Self>) {
        let has_subscriptions = self.is_signed_in();
        self.show(Step::Save(SaveStep { has_settings: true, has_subscriptions, problem: None, work: None }), cx);
    }

    fn choose_place(&self, cx: &Context<Self>) {
        cx.spawn(async move |this, cx| {
            let folder = documents().unwrap_or_default();
            let Ok(asked) = this.update(cx, |_, cx| cx.prompt_for_new_path(&folder, Some(&file_name()))) else {
                return;
            };
            match asked.await {
                Ok(Ok(Some(path))) => {
                    let _ = this.update(cx, |this, cx| this.save_to(path, cx));
                }
                Ok(Err(error)) => {
                    log::error!("asking where to save a backup: {error:#}");
                    let _ = this.update(cx, |this, cx| this.fail_saving(CANT_ASK_WHERE, cx));
                }
                _ => {}
            }
        })
        .detach();
    }

    // Saves what is ticked in the dialog.
    pub fn save_to(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let who = self.backend.youtube.account().identity();
        let Step::Save(step) = &mut self.step else { return };
        if step.work.is_some() || !self.presence.is_shown() {
            return;
        }
        let who = who.filter(|_| step.has_subscriptions);
        if !step.has_settings && who.is_none() {
            return;
        }
        let kept = step.has_settings.then(|| Kept::of(cx.global(), &infos(cx), &installed(cx)));
        let backend = self.backend.clone();
        step.problem = None;
        step.work = Some(cx.spawn(async move |this, cx| {
            let mut channels = None;
            if let Some(who) = who {
                let youtube = backend.youtube.clone();
                match backend.run(async move { Channel::subscribed(&youtube, &who).await }).await {
                    Ok(found) => channels = Some(found),
                    Err(error) => {
                        log::log!(
                            unless_offline(&error, Level::Error),
                            "the subscriptions for a backup didn't load: {error:#}"
                        );
                        let text = "Your subscriptions didn't load, so nothing was saved. Try again.";
                        let _ = this.update(cx, |this, cx| this.fail_saving(text, cx));
                        return;
                    }
                }
            }
            let target = path.clone();
            let saved = backend.run_blocking(move || save(&target, kept.as_ref(), channels.as_deref())).await;
            let _ = this.update(cx, |this, cx| {
                if let Err(error) = saved {
                    log::error!("a backup wasn't saved: {error:#}");
                    return this.fail_saving("The file couldn't be saved there. Try another folder.", cx);
                }
                this.leave(cx);
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                cx.emit(PageEvent::Notice(format!("Saved as {name}").into()));
            });
        }));
        cx.notify();
    }

    fn fail_saving(&mut self, text: &'static str, cx: &mut Context<Self>) {
        if let Step::Save(step) = &mut self.step {
            step.work = None;
            step.problem = Some(text);
        }
        cx.notify();
    }

    // Like `close`, from where there is no window. The next frame gives the keys back.
    fn leave(&mut self, cx: &mut Context<Self>) {
        self.presence.set(false);
        self.is_new = false;
        cx.notify();
    }

    pub fn choose_file(&self, cx: &Context<Self>) {
        let options = PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Choose a backup".into()),
        };
        cx.spawn(async move |this, cx| {
            let Ok(asked) = this.update(cx, |_, cx| cx.prompt_for_paths(options)) else { return };
            match asked.await {
                Ok(Ok(Some(paths))) => {
                    if let Some(path) = paths.into_iter().next() {
                        let _ = this.update(cx, |this, cx| this.open(path, cx));
                    }
                }
                Ok(Err(error)) => {
                    log::error!("asking for a backup: {error:#}");
                    let _ = this.update(cx, |this, cx| {
                        this.show(Step::Problem(CANT_ASK_WHICH), cx);
                    });
                }
                _ => {}
            }
        })
        .detach();
    }

    // Reads all of it before anything else happens.
    pub fn open(&self, path: PathBuf, cx: &Context<Self>) {
        let opened = self.backend.run_blocking(move || Ok(Opened::read(&path)));
        cx.spawn(async move |this, cx| {
            let opened = opened.await;
            let _ = this.update(cx, |this, cx| match opened {
                Ok(Ok(opened)) => this.show_opened(opened, cx),
                Ok(Err(problem)) => this.show(Step::Problem(problem.text()), cx),
                Err(error) => log::error!("a backup wasn't read: {error:#}"),
            });
        })
        .detach();
    }

    fn show_opened(&mut self, mut opened: Opened, cx: &mut Context<Self>) {
        let is_busy = self.is_subscribing();
        let Some(kept) = &opened.settings else {
            if is_busy {
                let text = "FerrisTube is still subscribing to the channels from another file. Wait until that's \
                            done, or cancel it first.";
                return self.show(Step::Problem(text), cx);
            }
            let (channels, left_out) = (opened.channels.take().unwrap_or_default(), opened.left_out);
            return self.want(channels, left_out, cx);
        };
        let restored = kept.restore(cx.global(), &infos(cx), &installed(cx));
        let has_channels = opened.channels.as_ref().is_some_and(|channels| !channels.is_empty());
        let step = RestoreStep {
            has_settings: true,
            has_subscriptions: has_channels && !is_busy && self.is_signed_in(),
            changed: restored.changed,
            left_out: restored.left_out,
            opened: Arc::new(opened),
            problem: None,
            work: None,
        };
        self.show(Step::Restore(step), cx);
    }

    fn restore(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Step::Restore(step) = &mut self.step else { return };
        if step.work.is_some() || !self.presence.is_shown() {
            return;
        }
        let (opened, has_settings, has_subscriptions) =
            (step.opened.clone(), step.has_settings, step.has_subscriptions);
        if !has_settings {
            return self.restore_channels(&opened, has_subscriptions, cx);
        }
        let (settings, path) = (cx.global::<Settings>().clone(), cx.global::<Folders>().settings.clone());
        let kept = self.backend.run_blocking(move || keep_settings(&settings, &path));
        step.problem = None;
        step.work = Some(cx.spawn_in(window, async move |this, cx| {
            let kept = kept.await;
            let _ = this.update_in(cx, |this, window, cx| {
                let Step::Restore(step) = &mut this.step else { return };
                step.work = None;
                if let Err(error) = kept {
                    log::error!("the settings weren't copied before a restore: {error:#}");
                    step.problem = Some("Your settings of today couldn't be copied first, so nothing was changed.");
                    return cx.notify();
                }
                let mut missing = None;
                if let Some(saved) = &opened.settings {
                    let restored = saved.restore(cx.global(), &infos(cx), &installed(cx));
                    missing = describe_missing(&restored.missing);
                    apply(restored, window, cx);
                    cx.emit(SettingsRestored);
                    // The window says it otherwise.
                    if missing.is_none() {
                        cx.emit(PageEvent::Notice("Your settings are restored.".into()));
                    }
                }
                if let Some(missing) = missing {
                    let channels = opened.channels.clone().filter(|_| has_subscriptions);
                    let channels = channels.map(|channels| (channels, opened.left_out));
                    return this.show(Step::Restored(RestoredStep { missing: missing.into(), channels }), cx);
                }
                this.restore_channels(&opened, has_subscriptions, cx);
            });
        }));
        cx.notify();
    }

    fn restore_channels(&mut self, opened: &Opened, is_wanted: bool, cx: &mut Context<Self>) {
        match &opened.channels {
            Some(channels) if is_wanted => self.want(channels.clone(), opened.left_out, cx),
            _ => self.leave(cx),
        }
    }

    fn want(&mut self, channels: Vec<Channel>, left_out: usize, cx: &mut Context<Self>) {
        self.wanted = Some(Wanted::new(channels, left_out));
        self.filter.update(cx, |filter, cx| filter.set_text("", cx));
        self.show(Step::Channels, cx);
        self.check(cx);
    }

    pub fn show_channels(&mut self, cx: &mut Context<Self>) {
        if self.wanted.is_some() {
            self.show(Step::Channels, cx);
        }
    }

    // Forgets the channels that are left.
    pub fn drop_channels(&mut self, cx: &mut Context<Self>) {
        if !self.is_subscribing() {
            self.wanted = None;
            cx.notify();
        }
    }

    // What the settings page says about the channels.
    pub fn state(&self) -> Option<SharedString> {
        self.wanted.as_ref().map(Wanted::state)
    }
}

fn installed(cx: &App) -> Vec<Installed> {
    UserExtensions::get(cx).all().iter().map(Into::into).collect()
}

fn infos(cx: &App) -> Vec<&'static Info> {
    cx.global::<Extensions>().infos().collect()
}

fn documents() -> Option<PathBuf> {
    UserDirs::new()?.document_dir().map(Path::to_owned)
}
