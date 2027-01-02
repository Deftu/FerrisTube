mod faults;
mod home_icon;
mod language;
mod licences;
mod lists;
mod options;
mod playback;
mod rows;
mod updates;
mod user_extensions;
mod words;

use std::path::PathBuf;
use std::rc::Rc;

use ferristube_ambient::INFO as AMBIENT;
use ferristube_backend::{Word, word};
use ferristube_dearrow::INFO as DEARROW;
use ferristube_extension::Info;
use ferristube_phone_sys::{HomeIcon, changes_icon, home_icon};
use ferristube_return_dislike::INFO as DISLIKES;
use ferristube_sponsorblock::INFO as SPONSORBLOCK;
use ferristube_tidy::INFO as TIDY;
use ferristube_ui::icons::Icon;
use ferristube_ui::theme::{Appearance, BRAND, Theme};
use gpui::prelude::*;
use gpui::{App, Context, Div, EventEmitter, Role, ScrollHandle, SharedString, Stateful, Task, Window, div, px, rgb};

use self::licences::Licences;
use self::lists::Lists;
use self::rows::{SIDE, heading, leads, row, switch_row, value};
use self::user_extensions::Fields;
use self::words::Words;
use crate::computers::show_tvs;
use crate::destination::{Destination, PageEvent};
use crate::downloads::DownloadList;
use crate::play_entries::Places;
use crate::press::Touchable;
use crate::settings::Settings;
use crate::sheet::Entry;
use crate::tabs::bar_height;
use crate::tools::Tools;
use crate::top_bar::title_bar;
use crate::updates::Updates;
use crate::user_extensions::UserExtensions;
use crate::wide::{READ, margin, page_insets};

// The small player mustn't cover the last row for good.
const LAST_SPACE: f32 = 140.0;
const SOURCE: &str = "https://github.com/Deftu/FerrisTube";
const SUPPORT: &str = "https://ko-fi.com/deftu";

// One of our tools, with a page of its own.
struct Tool {
    info: &'static Info,
    name: &'static str,
    has: fn(&str) -> Option<Words>,
}

static TOOLS: [Tool; 5] = [
    Tool { info: &SPONSORBLOCK, name: "SponsorBlock", has: words::sponsorblock },
    Tool { info: &DEARROW, name: "DeArrow", has: words::dearrow },
    Tool { info: &DISLIKES, name: "Dislike counts", has: words::dislikes },
    Tool { info: &TIDY, name: "Tidy up", has: words::tidy },
    Tool { info: &AMBIENT, name: "Ambient light", has: words::ambient },
];

const TIDY_UP: usize = 3;

// Below the switch of a tool that is off.
const COUNTS_ONCE_ON: &str = "It's off. What you choose below counts once you turn it on.";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    Main,
    Tool(usize),
    // How the app looks among the phone's others.
    HomeIcon,
    // Of single channels.
    Speeds,
    // What the person installed, and one of them.
    Extensions,
    Extension,
    ExtensionLicences,
    Licences,
    // One of them.
    Licence,
}

pub struct SettingsPage {
    place: Place,
    scroll: ScrollHandle,
    // Of the page behind a row. The main one stays where it was.
    inner_scroll: ScrollHandle,
    // The one that the system says it shows, and a change that it hasn't answered yet.
    home_icon: HomeIcon,
    icon_change: Option<Task<()>>,
    lists: Lists,
    fields: Fields,
    // The id of the extension whose page is open.
    opened: Option<SharedString>,
    licences: Licences,
    // YouTube's list of them, on its way.
    languages: Option<Task<()>>,
}

// What the shell has to do.
pub enum SettingsEvent {
    // Opens the page of paired computers.
    Computers,
    // Asks whether to install this file.
    Install(PathBuf),
    // Says why there's nothing to install.
    Refuse(SharedString),
}

impl EventEmitter<PageEvent> for SettingsPage {}
impl EventEmitter<SettingsEvent> for SettingsPage {}

impl SettingsPage {
    pub fn new(cx: &mut Context<Self>) -> Self {
        cx.observe(&Updates::of(cx), |_, _, cx| cx.notify()).detach();
        cx.observe(&UserExtensions::of(cx), |this, _, cx| this.follow_extensions(cx)).detach();
        let mut this = Self {
            place: Place::Main,
            scroll: ScrollHandle::new(),
            inner_scroll: ScrollHandle::new(),
            home_icon: home_icon(),
            icon_change: None,
            lists: Lists::new(cx),
            fields: Fields::default(),
            opened: None,
            licences: Licences::default(),
            languages: None,
        };
        this.follow_extensions(cx);
        this
    }

    pub fn is_main(&self) -> bool {
        self.place == Place::Main
    }

    // One step within the page. Returns whether there was one.
    pub fn has_step(&self) -> bool {
        self.place != Place::Main
    }

    pub fn go_back(&mut self, cx: &mut Context<Self>) -> bool {
        let was_inside = self.place != Place::Main;
        self.place = match self.place {
            Place::Licence => Place::Licences,
            Place::Extension => Place::Extensions,
            Place::ExtensionLicences => Place::Extension,
            _ => Place::Main,
        };
        cx.notify();
        was_inside
    }

    fn open(&mut self, place: Place, cx: &mut Context<Self>) {
        self.place = place;
        self.inner_scroll = ScrollHandle::new();
        cx.notify();
    }

    fn title(&self, cx: &App) -> SharedString {
        match self.place {
            Place::Main => word(Word::Settings, cx),
            Place::Tool(index) => TOOLS[index].name.into(),
            Place::HomeIcon => "App icon".into(),
            Place::Speeds => "Speed of channels".into(),
            Place::Extensions => "Your extensions".into(),
            Place::Extension => self.extension_name(cx),
            Place::ExtensionLicences | Place::Licences | Place::Licence => "Licences".into(),
        }
    }

    fn toggle(
        id: &'static str,
        name: &'static str,
        note: Option<&'static str>,
        field: Field<bool>,
        cx: &App,
    ) -> Stateful<Div> {
        let is_on = (field.get)(cx.global::<Settings>());
        switch_row(id, name.into(), note, is_on, cx.global::<Theme>()).on_click(move |_, _, cx| {
            Settings::change(|settings| (field.set)(settings, !is_on), cx);
            cx.refresh_windows();
        })
    }

    fn render_main(&self, theme: &Theme, cx: &Context<Self>) -> Div {
        let appearance = row("appearance", "Theme".into(), None, theme)
            .child(value(cx.global::<Settings>().appearance.short_name(), theme))
            .on_click(cx.listener(|_, _, _, cx| Self::offer_appearance(cx)));
        let icon = changes_icon().then(|| {
            let row = row("app-icon", "App icon".into(), None, theme).child(value(self.home_icon.name(), theme));
            leads(row, theme).on_click(cx.listener(|this, _, _, cx| this.open(Place::HomeIcon, cx)))
        });
        let tools = TOOLS.iter().enumerate().map(|(index, tool)| {
            let is_on = Tools::is_on(tool.info, cx);
            let row =
                row(tool.info.id, tool.name.into(), None, theme).child(value(if is_on { "On" } else { "Off" }, theme));
            leads(row, theme).on_click(cx.listener(move |this, _, _, cx| this.open(Place::Tool(index), cx)))
        });
        let extensions = leads(row("extensions", "Your extensions".into(), None, theme), theme)
            .on_click(cx.listener(|this, _, _, cx| this.open(Place::Extensions, cx)));
        let hides_shorts = switch_row("hide-shorts", "Hide Shorts".into(), None, playback::hides_shorts(cx), theme)
            .on_click(cx.listener(|this, _, _, cx| {
                if !playback::toggle_shorts(cx) {
                    this.open(Place::Tool(TIDY_UP), cx);
                }
            }));
        let downloads = leads(row("downloads", "Downloads".into(), None, theme), theme)
            .on_click(|_, _, cx| DownloadList::of(cx).update(cx, DownloadList::open_settings));
        let computers = leads(row("computers", "Your computers".into(), None, theme), theme)
            .on_click(cx.listener(|_, _, _, cx| cx.emit(SettingsEvent::Computers)));
        let tvs = leads(row("tvs", "Your TVs".into(), None, theme), theme).on_click(|_, _, cx| {
            if let Some(computers) = Places::computers(cx) {
                show_tvs(&computers, cx);
            }
        });
        let source = leads(row("source", "Source code".into(), None, theme), theme)
            .on_click(cx.listener(|_, _, _, cx| cx.emit(PageEvent::Go(Destination::Outside(SOURCE.into())))));
        let licences = leads(row("licences", "Licences".into(), None, theme), theme)
            .on_click(cx.listener(|this, _, _, cx| this.open_licences(cx)));
        let support =
            leads(row("support", "Support FerrisTube".into(), None, theme).child(value("Ko-fi", theme)), theme)
                .on_click(cx.listener(|_, _, _, cx| cx.emit(PageEvent::Go(Destination::Outside(SUPPORT.into())))));
        let heart = div()
            .id("heart")
            .role(Role::Button)
            .aria_label("Support FerrisTube on Ko-fi")
            .size(px(48.0))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .lights_up(theme)
            .child(Icon::Heart.view(20.0, rgb(BRAND)))
            .on_click(cx.listener(|_, _, _, cx| cx.emit(PageEvent::Go(Destination::Outside(SUPPORT.into())))));
        let version = div()
            .px(px(SIDE))
            .py_1()
            .flex()
            .items_center()
            .text_size(px(16.0))
            .child(div().flex_1().child("Version"))
            .child(heart)
            .child(value(env!("CARGO_PKG_VERSION"), theme));
        div()
            .child(heading("Look"))
            .child(appearance)
            .children(icon)
            .child(self.render_language(theme, cx))
            .child(heading("Playback"))
            .children(Self::render_playback(theme, cx))
            .child(downloads)
            .child(heading("Shorts"))
            .child(hides_shorts)
            .child(heading("Tools"))
            .children(tools.collect::<Vec<_>>())
            .child(extensions)
            .child(heading("Devices"))
            .child(computers)
            .child(tvs)
            .child(heading("About"))
            .child(version)
            .children(Self::render_updates(theme, cx))
            .child(source)
            .children(Self::render_faults(theme, cx))
            .child(support)
            .child(licences)
    }

    fn render_tool(&self, tool: &'static Tool, theme: &Theme, cx: &Context<Self>) -> Div {
        let (info, is_on) = (tool.info, Tools::is_on(tool.info, cx));
        let switch = switch_row("tool", tool.name.into(), (!is_on).then_some(COUNTS_ONCE_ON), is_on, theme).on_click(
            move |_, _, cx| {
                Tools::change(info, |choices| choices.is_on = Some(!is_on), cx);
                cx.refresh_windows();
            },
        );
        let credit = info.credit.map(|(_, address)| {
            leads(row("credit", "Website".into(), None, theme), theme)
                .on_click(cx.listener(move |_, _, _, cx| cx.emit(PageEvent::Go(Destination::Outside(address.into())))))
        });
        div().child(switch).child(self.render_options(info, tool.has, theme, cx)).children(credit)
    }

    fn offer_appearance(cx: &mut Context<Self>) {
        let chosen = cx.global::<Settings>().appearance;
        let entries = Appearance::ALL.map(|appearance| {
            let choose = move |_: &mut Window, cx: &mut App| {
                Settings::change(|settings| settings.appearance = appearance, cx);
                Settings::tell_appearance(cx);
                Settings::show_appearance(cx.window_appearance(), cx);
            };
            Entry::choice(appearance.name(), appearance == chosen, Rc::new(choose))
        });
        Self::offer("Theme", entries.into(), cx);
    }
}

// One of the choices in the settings file.
struct Field<T: 'static> {
    get: fn(&Settings) -> T,
    set: fn(&mut Settings, T),
}

impl<T> Clone for Field<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for Field<T> {}

macro_rules! field {
    ($($name:ident).+) => {
        Field { get: |settings| settings.$($name).+, set: |settings, value| settings.$($name).+ = value }
    };
}
use field;

impl Render for SettingsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let safe = page_insets(window);
        let theme = cx.global::<Theme>().clone();
        let leaver = cx.weak_entity();
        let bar = title_bar(self.title(cx), &theme, move |window, cx| {
            window.blur(cx);
            let _ = leaver.update(cx, |this, cx| {
                if !this.go_back(cx) {
                    cx.emit(PageEvent::Leave);
                }
            });
        });
        let body = match self.place {
            Place::Main => self.render_main(&theme, cx),
            Place::Tool(index) => self.render_tool(&TOOLS[index], &theme, cx),
            Place::HomeIcon => self.render_home_icons(&theme, cx),
            Place::Speeds => self.render_speeds(&theme, cx),
            Place::Extensions => self.render_extensions(&theme, cx),
            Place::Extension => self.render_one_extension(&theme, cx),
            Place::Licences => self.render_licences(&theme, cx),
            Place::ExtensionLicences | Place::Licence => div(),
        };
        let scroll = if self.place == Place::Main { &self.scroll } else { &self.inner_scroll };
        div()
            .size_full()
            .pt(safe.top)
            .pl(safe.left)
            .pr(safe.right)
            .pb(window.keyboard().bottom)
            .flex()
            .flex_col()
            .bg(theme.background)
            .child(bar)
            .child(if matches!(self.place, Place::Licence | Place::ExtensionLicences) {
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .child(self.render_licence(bar_height(window), margin(READ, window), &theme))
                    .into_any_element()
            } else {
                div()
                    .id("settings-page")
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_y_scroll()
                    .restrict_scroll_to_axis()
                    .track_scroll(scroll)
                    .child(body.pb(px(LAST_SPACE) + bar_height(window)).px(margin(READ, window)))
                    .into_any_element()
            })
    }
}
