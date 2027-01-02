use std::env::{args, current_exe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use anyhow::{Result, ensure};
use ferristube_innertube::video_id;
use ferristube_links_sys::{Browser, Registry, SCHEME, link_argument};
use ferristube_notifications_sys::Center;
use gpui::prelude::*;
use gpui::{App, Global, Task, TaskExt};
use serde::{Deserialize, Serialize};
use url::Url;

use crate::feel::{START_FLAG, forget_start};
use crate::navigation::Place;
use crate::settings::Settings;

// Of the files that extensions come in.
const PACKAGE: &str = ".ferristube";

// The uninstaller starts the program with it.
const FORGET_FLAG: &str = "--forget-links";

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedLinks {
    pub is_on: bool,
    // Takes the links that FerrisTube can't show.
    pub browser: Option<Browser>,
}

// The link to show, which is empty without one. Nothing if there is no reason to start the app.
pub fn first_link(registry: Registry, saved: &SavedLinks) -> Option<String> {
    let Some(link) = link_argument() else {
        let argument = args().nth(1).unwrap_or_default();
        if argument == FORGET_FLAG {
            forget_links(registry, saved);
            forget_start(registry);
            let (center, _clicks) = Center::start();
            center.clear();
            center.unregister();
            center.close();
            return None;
        }
        if argument == START_FLAG || Place::at(&argument).is_some() {
            return Some(argument);
        }
        return Some(video_id(&argument).map(|id| format!("https://www.youtube.com/watch?v={id}")).unwrap_or_default());
    };
    link_to_show(registry, saved, link)
}

// The same for a link or a file that another program opens in this one. Nothing if it goes to the browser instead.
pub fn link_to_show(registry: Registry, saved: &SavedLinks, link: String) -> Option<String> {
    if let Some((scheme, address)) = link.split_once(':')
        && scheme.eq_ignore_ascii_case(SCHEME)
    {
        return Place::at(address).map(|_| address.to_owned());
    }
    if package_path(&link).is_some() {
        return Some(link);
    }
    // A Mac names a file by its address.
    if let Some(file) = Url::parse(&link).ok().filter(|link| link.scheme() == "file") {
        let path = file.to_file_path().ok()?.into_os_string().into_string().ok()?;
        return package_path(&path).map(|_| path);
    }
    let link = web_link(&link)?;
    if saved.is_on && Place::at(link.as_str()).is_some() {
        return Some(link.into());
    }
    if let Err(error) = registry.open(&link, saved.browser.as_ref()) {
        log::error!("a link wasn't opened: {error:#}");
    }
    None
}

// A file of an extension that the person has opened. One in a network could tell a stranger who they are.
pub fn package_path(link: &str) -> Option<PathBuf> {
    let has_ending = link.len() > PACKAGE.len()
        && link.get(link.len() - PACKAGE.len()..).is_some_and(|ending| ending.eq_ignore_ascii_case(PACKAGE));
    let is_in_network = link.starts_with(['\\', '/']) && link[1..].starts_with(['\\', '/']);
    let path = Path::new(link);
    (has_ending && !is_in_network && path.is_absolute()).then(|| path.to_owned())
}

fn web_link(text: &str) -> Option<Url> {
    Url::parse(text).ok().filter(|link| matches!(link.scheme(), "http" | "https"))
}

// For the end of the program on this computer, or of everything it has saved.
pub fn forget_links(registry: Registry, saved: &SavedLinks) {
    let forget = || {
        // Another copy of the program can have taken its place.
        if !registry.is_registered(&current_exe()?) {
            return Ok(());
        }
        let is_default = is_any_default(registry);
        registry.unregister()?;
        if is_default { registry.open_settings(saved.browser.as_ref()) } else { Ok(()) }
    };
    if let Err(error) = forget() {
        log::error!("the app still opens YouTube's links: {error:#}");
    }
}

fn is_any_default(registry: Registry) -> bool {
    registry.is_default("https") || registry.is_default("http")
}

// Never comes back here, even if Windows gives all links to FerrisTube.
pub fn open_in_browser(url: &str, cx: &App) {
    let Some(link) = web_link(url) else {
        log::warn!("a link stays closed, as it isn't one of the web");
        return;
    };
    let registry = cx.global::<Links>().registry;
    let browser = cx.global::<Settings>().links.browser.clone();
    cx.spawn(async move |cx| {
        let (link, is_open) = cx
            .background_spawn(async move {
                if !registry.is_default(link.scheme()) {
                    return (link, false);
                }
                if let Err(error) = registry.open(&link, browser.as_ref()) {
                    log::error!("a link wasn't opened: {error:#}");
                }
                (link, true)
            })
            .await;
        if !is_open {
            cx.update(|cx| cx.open_url(link.as_str()));
        }
    })
    .detach();
}

// What Windows does with links, as far as it's known.
pub struct Links {
    registry: Registry,
    state: State,
    job: Arc<Job>,
}

impl Global for Links {}

#[derive(Default)]
struct Job {
    is_wanted: AtomicBool,
    // Only one at a time, because they depend on what is in the registry.
    turn: Mutex<()>,
}

#[derive(Clone, Debug, Default, PartialEq)]
struct State {
    is_registered: bool,
    is_default: bool,
    // Windows' default, unless that is FerrisTube.
    default: Option<Browser>,
    browsers: Vec<Browser>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Off,
    // The rest is up to the user, in Windows' settings.
    TurningOn,
    On,
    TurningOff,
}

impl Links {
    pub fn start(registry: Registry, cx: &mut App) {
        let is_on = cx.global::<Settings>().links.is_on;
        let job = Job { is_wanted: AtomicBool::new(is_on), ..Job::default() };
        cx.set_global(Self { registry, state: State::default(), job: Arc::new(job) });
        if is_on || current_exe().is_ok_and(|program| registry.is_registered(&program)) {
            Self::refresh(cx);
        }
    }

    pub fn stage(&self, cx: &App) -> Stage {
        match (cx.global::<Settings>().links.is_on, self.state.is_registered, self.state.is_default) {
            (_, false, _) => Stage::Off,
            (true, true, false) => Stage::TurningOn,
            (true, true, true) => Stage::On,
            (false, true, _) => Stage::TurningOff,
        }
    }

    pub fn browsers(&self) -> &[Browser] {
        &self.state.browsers
    }

    // Where links go that FerrisTube can't show.
    pub fn browser<'a>(&'a self, cx: &'a App) -> Option<&'a Browser> {
        let saved = cx.global::<Settings>().links.browser.as_ref();
        let State { is_registered, default, browsers, .. } = &self.state;
        let saved = saved.filter(|saved| browsers.is_empty() || browsers.iter().any(|browser| browser.id == saved.id));
        if *is_registered { saved.or(default.as_ref()) } else { default.as_ref().or(saved) }.or(browsers.first())
    }

    pub fn choose(browser: Browser, cx: &mut App) {
        cx.global_mut::<Settings>().links.browser = Some(browser);
        cx.global::<Settings>().save(cx);
        cx.refresh_windows();
    }

    pub fn refresh(cx: &mut App) {
        Self::settle(false, cx).detach_and_log_err(cx);
    }

    pub fn turn(is_on: bool, cx: &mut App) -> Task<Result<()>> {
        cx.global_mut::<Settings>().links.is_on = is_on;
        cx.global::<Settings>().save(cx);
        cx.global::<Self>().job.is_wanted.store(is_on, Ordering::Relaxed);
        let settled = Self::settle(is_on, cx);
        cx.spawn(async move |cx| {
            let result = settled.await;
            let settings = cx.update(|cx| {
                let stage = cx.global::<Self>().stage(cx);
                if is_on && stage == Stage::Off {
                    cx.global_mut::<Settings>().links.is_on = false;
                    cx.global::<Self>().job.is_wanted.store(false, Ordering::Relaxed);
                }
                // It's the last chance to learn the user's own browser.
                if is_on && let Some(browser) = cx.global::<Self>().browser_before(cx) {
                    cx.global_mut::<Settings>().links.browser = Some(browser);
                }
                cx.global::<Settings>().save(cx);
                matches!(stage, Stage::TurningOn | Stage::TurningOff).then(|| Self::open_settings(cx))
            });
            match settings {
                Some(settings) => result.and(settings.await),
                None => result,
            }
        })
    }

    fn browser_before(&self, cx: &App) -> Option<Browser> {
        self.state.default.as_ref().or_else(|| self.browser(cx)).cloned()
    }

    // Where the user finishes what they started here.
    pub fn open_settings(cx: &App) -> Task<Result<()>> {
        let links = cx.global::<Self>();
        let registry = links.registry;
        let browser = (links.stage(cx) == Stage::TurningOff).then(|| links.browser(cx).cloned()).flatten();
        let opened = cx.background_spawn(async move { registry.open_settings(browser.as_ref()) });
        // Without a page of the system's for it, this has changed the default already.
        cx.spawn(async move |cx| {
            let result = opened.await;
            cx.update(Self::refresh);
            result
        })
    }

    // Makes the registry match the setting as far as it can, and learns what Windows does now.
    fn settle(is_new: bool, cx: &App) -> Task<Result<()>> {
        let links = cx.global::<Self>();
        let (registry, job) = (links.registry, links.job.clone());
        let work = cx.background_spawn(async move {
            let _turn = job.turn.lock().unwrap_or_else(PoisonError::into_inner);
            let result = job.settle(registry, is_new);
            (result, State::read(registry))
        });
        cx.spawn(async move |cx| {
            let (result, state) = work.await;
            cx.update(|cx| {
                if cx.global::<Self>().state != state {
                    cx.global_mut::<Self>().state = state;
                    cx.refresh_windows();
                }
            });
            result
        })
    }
}

impl Job {
    fn settle(&self, registry: Registry, is_new: bool) -> Result<()> {
        let program = current_exe()?;
        let is_registered = registry.is_registered(&program);
        if self.is_wanted.load(Ordering::Relaxed) {
            // It may have been moved. Another copy that is still there keeps the links until the user turns this on.
            if registry.is_misplaced() || (is_new && !is_registered) {
                registry.register(&program)?;
                ensure!(registry.is_registered(&program), "the registration didn't last");
            } else {
                registry.renew()?;
            }
        } else if is_registered && !is_any_default(registry) {
            // Before that, removing it would leave the user without a browser.
            registry.unregister()?;
        }
        Ok(())
    }
}

impl State {
    fn read(registry: Registry) -> Self {
        Self {
            is_registered: current_exe().is_ok_and(|program| registry.is_registered(&program)),
            is_default: registry.is_default("https") && registry.is_default("http"),
            default: registry.default_browser(),
            browsers: registry.browsers(),
        }
    }
}
