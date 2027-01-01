use std::rc::Rc;

use ferristube_innertube::{Locale, LocaleChoice, LocaleMenu};
use gpui::prelude::*;
use gpui::{App, Context, Entity, EventEmitter, Global, SharedString, Task};
use log::Level;

use crate::backend::{Backend, unless_offline};
use crate::page_direction::PageDirection;
use crate::settings::Settings;
use crate::theme::{Appearance, Theme};

// The language, the location and Restricted Mode, which are part of every request to YouTube.
pub struct Preferences {
    backend: Backend,
    menu: Option<Menu>,
    has_failed: bool,
    load: Option<Task<()>>,
}

struct Menu {
    languages: Choices,
    locations: Choices,
    is_stale: bool,
}

struct Choices {
    all: Rc<[Choice]>,
    // What YouTube decided on, for as long as nothing is chosen.
    default: SharedString,
}

#[derive(Clone)]
pub struct Choice {
    pub code: SharedString,
    pub name: SharedString,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum List {
    Language,
    Location,
}

// What YouTube sent before is out of date.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Changed {
    // Only the pages. A video goes on.
    Pages,
    // Which videos there are, too.
    Videos,
}

struct Shared(Entity<Preferences>);

impl Global for Shared {}

impl EventEmitter<Changed> for Preferences {}

impl Preferences {
    // Goes before the first request.
    pub fn start(cx: &mut App) -> Entity<Self> {
        if let Some(Shared(this)) = cx.try_global() {
            return this.clone();
        }
        let backend = cx.global::<Backend>().clone();
        let this = cx.new(|_| Self { backend, menu: None, has_failed: false, load: None });
        this.read(cx).tell_youtube(cx);
        PageDirection::follow(cx);
        this.update(cx, |this, cx| this.find_language(cx));
        cx.set_global(Shared(this.clone()));
        this
    }

    pub fn of(cx: &App) -> Entity<Self> {
        cx.global::<Shared>().0.clone()
    }

    fn tell_youtube(&self, cx: &App) {
        let settings = cx.global::<Settings>();
        self.backend.youtube.set_locale(Locale {
            language: settings.language.clone(),
            region: settings.location.clone(),
            is_restricted: settings.restricted_mode,
        });
    }

    // Costs no request of its own: every other one waits for the same answer.
    fn find_language(&self, cx: &mut Context<Self>) {
        if cx.global::<Settings>().language.is_some() {
            return;
        }
        let youtube = self.backend.youtube.clone();
        let found = self.backend.run(async move { youtube.language().await });
        cx.spawn(async move |_, cx| {
            // Without one, the pages don't load either, and say so.
            let Ok(found) = found.await else { return };
            cx.update(|cx| {
                let settings = cx.global_mut::<Settings>();
                if settings.found_language.as_ref() != Some(&found) {
                    settings.found_language = Some(found);
                    cx.global::<Settings>().save(cx);
                    PageDirection::follow(cx);
                }
            });
        })
        .detach();
    }

    pub fn load(&mut self, cx: &mut Context<Self>) {
        if self.load.is_some() || self.menu.as_ref().is_some_and(|menu| !menu.is_stale) {
            return;
        }
        self.has_failed = false;
        let youtube = self.backend.youtube.clone();
        let loaded = self.backend.run(async move { youtube.locale_menu().await });
        self.load = Some(cx.spawn(async move |this, cx| {
            let loaded = loaded.await;
            let _ = this.update(cx, |this, cx| {
                this.load = None;
                match loaded {
                    Ok(menu) => this.menu = Some(Menu::new(menu)),
                    Err(error) => {
                        log::log!(
                            unless_offline(&error, Level::Warn),
                            "the languages and countries didn't load: {error:#}"
                        );
                        this.has_failed = true;
                    }
                }
                cx.notify();
                // The settings show them too.
                cx.refresh_windows();
            });
        }));
        cx.notify();
    }

    // The names were in another language, or for someone else.
    pub fn forget(&mut self, _: &mut Context<Self>) {
        self.load = None;
        if let Some(menu) = &mut self.menu {
            menu.is_stale = true;
        }
    }

    pub fn has_failed(&self) -> bool {
        self.has_failed && self.menu.is_none()
    }

    pub fn choices(&self, list: List) -> Option<Rc<[Choice]>> {
        Some(self.menu.as_ref()?.of(list).all.clone())
    }

    pub fn chosen(&self, list: List, cx: &App) -> Option<usize> {
        let choices = self.menu.as_ref()?.of(list);
        let code = list.code(cx.global()).unwrap_or(&choices.default);
        choices.all.iter().position(|choice| choice.code == code)
    }

    // Empty until YouTube's list is there.
    pub fn name(&self, list: List, cx: &App) -> SharedString {
        let choices = self.menu.as_ref().map(|menu| &menu.of(list).all);
        let choice = self.chosen(list, cx).and_then(|index| choices?.get(index));
        choice.map_or_else(SharedString::default, |choice| choice.name.clone())
    }

    pub fn choose(&mut self, list: List, index: usize, cx: &mut Context<Self>) {
        let choice = self.menu.as_ref().and_then(|menu| menu.of(list).all.get(index));
        let Some(code) = choice.map(|choice| choice.code.to_string()) else { return };
        if self.chosen(list, cx) == Some(index) {
            return;
        }
        let settings = cx.global_mut::<Settings>();
        match list {
            List::Language => settings.language = Some(code),
            List::Location => settings.location = Some(code),
        }
        self.apply(Changed::Pages, cx);
        self.forget(cx);
        self.load(cx);
    }

    pub fn set_restricted(&mut self, is_on: bool, cx: &mut Context<Self>) {
        cx.global_mut::<Settings>().restricted_mode = is_on;
        self.apply(Changed::Videos, cx);
    }

    // For settings that were changed already.
    pub fn apply(&self, change: Changed, cx: &mut Context<Self>) {
        cx.global::<Settings>().save(cx);
        self.tell_youtube(cx);
        PageDirection::follow(cx);
        cx.emit(change);
        cx.refresh_windows();
    }

    pub fn set_appearance(appearance: Appearance, cx: &mut App) {
        cx.global_mut::<Settings>().appearance = appearance;
        cx.global::<Settings>().save(cx);
        cx.set_global(Theme::chosen(cx.global::<Settings>().appearance, cx.window_appearance(), cx));
        cx.refresh_windows();
    }
}

impl Menu {
    fn new(menu: LocaleMenu) -> Self {
        Self {
            languages: Choices::new(menu.languages, menu.language),
            locations: Choices::new(menu.regions, menu.region),
            is_stale: false,
        }
    }

    fn of(&self, list: List) -> &Choices {
        match list {
            List::Language => &self.languages,
            List::Location => &self.locations,
        }
    }
}

impl Choices {
    fn new(choices: Vec<LocaleChoice>, default: String) -> Self {
        let choices = choices.into_iter().map(|choice| Choice { code: choice.code.into(), name: choice.name.into() });
        Self { all: choices.collect(), default: default.into() }
    }
}

impl List {
    fn code(self, settings: &Settings) -> Option<&str> {
        match self {
            Self::Language => settings.language.as_deref(),
            Self::Location => settings.location.as_deref(),
        }
    }
}
