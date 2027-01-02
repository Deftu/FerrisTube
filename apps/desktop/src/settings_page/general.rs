use std::rc::Rc;

use anyhow::Result;
use ferristube_gpui_sys::SYSTEM;
use ferristube_links_sys::Registry;
use ferristube_voice_sys::is_supported as can_listen;
use gpui::prelude::*;
use gpui::{
    AnimationExt, AnimationPhase, Context, Div, FontWeight, KeyDownEvent, SharedString, SpringAnimation, Stateful,
    Task, Window, canvas, div, px,
};

use super::buttons::button;
use super::rows::{card, dependent, heading, row};
use super::toggles::GENERAL;
use super::{OptionId, SettingsPage};
use crate::app_icon::AppIcon;
use crate::backend::Backend;
use crate::background::IS_SUPPORTED as CAN_RUN_IN_BACKGROUND;
use crate::browser::{Links, Stage, open_in_browser};
use crate::desktop_notifications::IS_SUPPORTED as HAS_NOTIFICATIONS;
use crate::form::{GLIDE, dropdown, focusable, menu, menu_entry};
use crate::navigation::PageEvent;
use crate::page_direction::{PageDirection, arrow_key};
use crate::preferences::{List, Preferences};
use crate::settings::Settings;
use crate::start_page::StartPage;
use crate::theme::Theme;

const ICON_CARD: f32 = 144.0;
const BROWSER_MENU: OptionId = ("youtube-links", "links-browser");

const LANGUAGE_MENU: OptionId = ("youtube", "language");
const DIRECTION_MENU: OptionId = ("youtube", "page-direction");
const LOCATION_MENU: OptionId = ("youtube", "location");
const START_MENU: OptionId = ("start", "start-page");

pub const NOTIFICATIONS: (&str, &str) = ("desktop-notifications", "Desktop notifications");

pub const KEEPS_RUNNING: (&str, &str, &str) = (
    "keeps-running",
    "Keep running in the background",
    SYSTEM.words(
        "When you close the window, notifications and downloads go on, and FerrisTube stays as an icon beside the \
         clock. To quit, right-click that icon.",
        if SYSTEM.has_menu_bar {
            "When you close the window, notifications and downloads go on, and FerrisTube stays as an icon in the menu \
             bar. To quit, use the menu of that icon."
        } else {
            "When you close the window, notifications and downloads go on, and FerrisTube stays as an icon beside the \
             clock. To quit, use the menu of that icon. Some desktops, like GNOME, have no place for such icons. There, \
             FerrisTube quits when you close the window."
        },
    ),
);

pub const CONTINUES_IN_PIP: (&str, &str, &str) = (
    "continues-in-pip",
    "Continue in picture-in-picture",
    "If a video is playing when you close the window, it goes on in a small one.",
);

pub const START_PAGE: (&str, &str, &str) =
    (START_MENU.1, "Start page", "What FerrisTube opens with. Home opens instead of a page that needs you to sign in.");

pub const CLEAN_LINKS: (&str, &str, &str) = (
    "clean-links",
    "Remove tracking from links you share",
    "YouTube can add a code to a link that tells it who shared the link. With this on, the code is left out.",
);

pub const EXACT_DATES: (&str, &str, &str) = (
    "exact-dates",
    "Show exact upload dates",
    SYSTEM.words(
        "Shows the date below a video in your Windows format, instead of “2 weeks ago”. Point at a video that you have \
         opened to see its date too. YouTube only sends the day, not the time.",
        "Shows the date below a video in your system's format, instead of “2 weeks ago”. Point at a video that you \
         have opened to see its date too. YouTube only sends the day, not the time.",
    ),
);

pub const LANGUAGE: (&str, &str, &str) = (
    LANGUAGE_MENU.1,
    "Display language",
    "For what YouTube sends, like titles, dates and comments. Most of FerrisTube's own text stays in English.",
);

pub const DIRECTION: (&str, &str, &str) = (
    DIRECTION_MENU.1,
    "Page direction",
    "The side that pages start on. Automatic follows the display language, so Arabic and Hebrew start on the right.",
);

pub const LOCATION: (&str, &str, &str) =
    (LOCATION_MENU.1, "Location", "Changes which videos YouTube suggests. It doesn't change your language.");

pub const RESTRICTED: (&str, &str, &str) = (
    "restricted-mode",
    "Restricted Mode",
    "Helps hide potentially mature videos. No filter is 100% accurate. Comments are hidden too. This only applies to \
     this device.",
);

pub const YOUTUBE_SETTINGS: (&str, &str) = ("youtube-settings", "Settings on youtube.com");
const YOUTUBE_SETTINGS_PAGE: &str = "https://www.youtube.com/account";

pub const YOUTUBE_LINKS: (&str, &str) = ("youtube-links", "Open YouTube links in FerrisTube");

pub const APP_ICON: (&str, &str, &str) = (
    "app-icon",
    "App icon",
    SYSTEM.words(
        "Changes the icon in the app, on the taskbar, and on your shortcuts to FerrisTube. A pinned taskbar icon can \
         take a moment to catch up.",
        "Changes the icon in the app, and in the Dock while FerrisTube is open.",
    ),
);

type Switch = fn(&mut Settings) -> &mut bool;

// A dropdown and what is in it.
pub(super) struct Choice<N> {
    pub menu: OptionId,
    // Only asked for while the menu is open.
    pub names: N,
    pub count: usize,
    pub chosen: Option<usize>,
    pub name: SharedString,
}

impl SettingsPage {
    pub(super) fn render_general(&self, theme: &Theme, window: &Window, cx: &Context<Self>) -> Div {
        self.render_toggles(GENERAL, theme, cx)
            .child(self.render_start_page(theme, window, cx))
            .when(HAS_NOTIFICATIONS, |page| page.child(self.render_notifications(theme, cx)))
            .when(CAN_RUN_IN_BACKGROUND, |page| page.child(self.render_background(theme, cx)))
            .child(self.render_youtube(theme, window, cx))
            .when(can_listen(), |page| page.child(self.render_voice(theme, window, cx)))
            .child(self.render_sharing(theme, cx))
            .when(Registry::IS_SUPPORTED, |page| page.child(self.render_links(theme, window, cx)))
            .when(SYSTEM.changes_icons, |page| page.child(self.render_app_icons(theme, cx)))
            .child(self.render_backup(theme, cx))
            .child(self.render_your_data(theme, cx))
    }

    fn render_start_page(&self, theme: &Theme, window: &Window, cx: &Context<Self>) -> Div {
        let chosen = cx.global::<Settings>().start_page;
        let choice = Choice {
            menu: START_MENU,
            names: || StartPage::ALL.iter().map(|page| page.label(cx)).collect(),
            count: StartPage::ALL.len(),
            chosen: StartPage::ALL.iter().position(|page| *page == chosen),
            name: chosen.label(cx),
        };
        let menu = self.render_dropdown(choice, theme, window, cx, |index, cx| {
            if let Some(page) = StartPage::ALL.get(index) {
                cx.global_mut::<Settings>().start_page = *page;
                cx.global::<Settings>().save(cx);
                cx.notify();
            }
        });
        let (id, name, description) = START_PAGE;
        let row = row(("row", 4_usize), name, Some(description), theme).child(menu);
        let row = self.marked(row, id, theme, cx);
        div().child(heading("Startup", None, theme)).child(card(theme).child(row))
    }

    fn render_sharing(&self, theme: &Theme, cx: &Context<Self>) -> Div {
        let settings = cx.global::<Settings>();
        let switches: [(_, _, Switch); 2] = [
            (CLEAN_LINKS, settings.clean_links, |settings| &mut settings.clean_links),
            (EXACT_DATES, settings.exact_dates, |settings| &mut settings.exact_dates),
        ];
        let switches = switches.map(|((id, name, description), is_on, setting)| {
            self.switch_row(id, name, Some(description), is_on, true, theme, cx).on_click(cx.listener(
                move |_, _, _, cx| {
                    *setting(cx.global_mut::<Settings>()) = !is_on;
                    cx.global::<Settings>().save(cx);
                    cx.refresh_windows();
                },
            ))
        });
        div().child(heading("Links and dates", None, theme)).child(card(theme).children(switches))
    }

    fn render_notifications(&self, theme: &Theme, cx: &Context<Self>) -> Div {
        let is_signed_in = cx.global::<Backend>().youtube.account().is_signed_in();
        let is_on = is_signed_in && cx.global::<Settings>().desktop_notifications;
        let description = if is_signed_in {
            "Shows your new YouTube notifications on your desktop while FerrisTube is running."
        } else {
            "Sign in to see your new YouTube notifications on your desktop."
        };
        let (id, name) = NOTIFICATIONS;
        let row = self.switch_row(id, name, Some(description), is_on, is_signed_in, theme, cx);
        let row = row.when(is_signed_in, |row| {
            row.on_click(cx.listener(move |_, _, _, cx| {
                Self::change(|settings| settings.desktop_notifications = !is_on, cx);
            }))
        });
        div().child(heading("Notifications", None, theme)).child(card(theme).child(dependent(row, is_signed_in)))
    }

    fn render_background(&self, theme: &Theme, cx: &Context<Self>) -> Div {
        let settings = cx.global::<Settings>();
        let (keeps_running, continues) = (settings.keeps_running, settings.continues_in_pip);
        let (id, name, description) = KEEPS_RUNNING;
        let first = self.switch_row(id, name, Some(description), keeps_running, true, theme, cx).on_click(
            cx.listener(move |_, _, _, cx| Self::change(|settings| settings.keeps_running = !keeps_running, cx)),
        );
        let (id, name, description) = CONTINUES_IN_PIP;
        let second = self.switch_row(id, name, Some(description), continues, keeps_running, theme, cx);
        let second = second.when(keeps_running, |row| {
            row.on_click(cx.listener(move |_, _, _, cx| {
                Self::change(|settings| settings.continues_in_pip = !continues, cx);
            }))
        });
        div()
            .child(heading("Closing the window", None, theme))
            .child(card(theme).child(first).child(dependent(second, keeps_running).pl_6()))
    }

    pub(super) fn change(change: impl FnOnce(&mut Settings), cx: &mut Context<Self>) {
        change(cx.global_mut::<Settings>());
        cx.global::<Settings>().save(cx);
        cx.notify();
    }

    fn render_youtube(&self, theme: &Theme, window: &Window, cx: &Context<Self>) -> Div {
        let locale = |index: usize, list, menu, (id, name, description)| {
            let row = row(("row", index), name, Some(description), theme);
            self.marked(row.child(self.render_locale(list, menu, theme, window, cx)), id, theme, cx)
        };
        let language = locale(1, List::Language, LANGUAGE_MENU, LANGUAGE);
        let location = locale(2, List::Location, LOCATION_MENU, LOCATION);
        let (id, name, description) = RESTRICTED;
        let is_on = cx.global::<Settings>().restricted_mode;
        let restricted = self.switch_row(id, name, Some(description), is_on, true, theme, cx).on_click(cx.listener(
            move |_, _, _, cx| {
                let preferences = Preferences::of(cx);
                preferences.update(cx, |preferences, cx| preferences.set_restricted(!is_on, cx));
            },
        ));
        let (id, name) = YOUTUBE_SETTINGS;
        let open = button("open-youtube-settings", "Open", theme)
            .on_click(|_, _, cx| open_in_browser(YOUTUBE_SETTINGS_PAGE, cx));
        let site = self.marked(row(("row", 3_usize), name, None, theme).child(open), id, theme, cx);
        let direction = self.render_direction(theme, window, cx);
        let rows = card(theme).child(language).child(direction).child(location).child(restricted).child(site);
        div().child(heading("YouTube", None, theme)).child(rows)
    }

    fn render_direction(&self, theme: &Theme, window: &Window, cx: &Context<Self>) -> Stateful<Div> {
        let chosen = cx.global::<Settings>().page_direction;
        let choice = Choice {
            menu: DIRECTION_MENU,
            names: || PageDirection::ALL.iter().map(|direction| direction.name().into()).collect(),
            count: PageDirection::ALL.len(),
            chosen: PageDirection::ALL.iter().position(|direction| *direction == chosen),
            name: chosen.name().into(),
        };
        let menu = self.render_dropdown(choice, theme, window, cx, |index, cx| {
            if let Some(direction) = PageDirection::ALL.get(index) {
                Self::change(|settings| settings.page_direction = *direction, cx);
                PageDirection::follow(cx);
            }
        });
        let (id, name, description) = DIRECTION;
        self.marked(row(("row", 5_usize), name, Some(description), theme).child(menu), id, theme, cx)
    }

    fn render_locale(&self, list: List, menu: OptionId, theme: &Theme, window: &Window, cx: &Context<Self>) -> Div {
        let shared = Preferences::of(cx);
        let preferences = shared.read(cx);
        let Some(choices) = preferences.choices(list) else {
            if preferences.has_failed() {
                let retry = button(menu.1, "Try again", theme);
                return div().child(retry.on_click(move |_, _, cx| shared.update(cx, Preferences::load)));
            }
            let load =
                canvas(move |_, _, cx| cx.defer(move |cx| shared.update(cx, Preferences::load)), |_, _, _, _| {});
            return div().text_color(theme.text_secondary).child("Loading...").child(load.absolute());
        };
        let choice = Choice {
            menu,
            names: || choices.iter().map(|choice| choice.name.clone()).collect(),
            count: choices.len(),
            chosen: preferences.chosen(list, cx),
            name: preferences.name(list, cx),
        };
        self.render_dropdown(choice, theme, window, cx, move |index, cx| {
            shared.update(cx, |preferences, cx| preferences.choose(list, index, cx));
        })
    }

    fn render_links(&self, theme: &Theme, window: &Window, cx: &Context<Self>) -> Div {
        let links = cx.global::<Links>();
        let stage = links.stage(cx);
        let browser = links.browser(cx).map_or("your browser", |browser| &browser.name);
        let text = match stage {
            Stage::Off => format!(
                "When this is on, YouTube links that you click in other apps open here. {} All other links still open \
                 in {browser}.",
                SYSTEM.words(
                    "Windows will ask you to make FerrisTube your default browser.",
                    "FerrisTube becomes your default browser for that.",
                )
            ),
            Stage::TurningOn => format!(
                "{} All other links still open in {browser}.",
                SYSTEM.words(
                    "One step is left. In Windows Settings, choose FerrisTube for both HTTP and HTTPS.",
                    "Another app is your default browser now, so YouTube links open there.",
                )
            ),
            Stage::On => {
                format!("YouTube links that you click in other apps open here. All other links open in {browser}.")
            }
            Stage::TurningOff => format!(
                "All links open in {browser} again. To finish, make {browser} your default browser{}.",
                SYSTEM.words(" in Windows Settings", "")
            ),
        };
        let is_on = matches!(stage, Stage::TurningOn | Stage::On);
        let (id, name) = YOUTUBE_LINKS;
        let switch =
            self.switch_row(id, name, None, is_on, true, theme, cx).on_click(cx.listener(move |_, _, _, cx| {
                let turned = Links::turn(!is_on, cx);
                Self::tell_failure(turned, cx);
            }));
        let rows = card(theme)
            .child(switch)
            .when(matches!(stage, Stage::TurningOn | Stage::TurningOff), |rows| {
                let label = match stage {
                    _ if SYSTEM.is_windows => "Open".into(),
                    Stage::TurningOn => "Use FerrisTube".into(),
                    _ => format!("Use {browser}"),
                };
                let open = button("links-settings", label, theme)
                    .on_click(cx.listener(|_, _, _, cx| Self::tell_failure(Links::open_settings(cx), cx)));
                rows.child(
                    row("links-step", SYSTEM.words("Windows Settings", "Default browser"), None, theme).child(open),
                )
            })
            .when(stage != Stage::Off, |rows| {
                let menu = self.render_browsers(theme, window, cx);
                rows.child(row("links-browser-row", "Browser for all other links", None, theme).child(menu))
            });
        let description =
            div().pb_2().text_size(px(12.0)).line_height(px(18.0)).text_color(theme.text_secondary).child(text);
        div().child(heading("YouTube links", None, theme)).child(description).child(rows)
    }

    fn tell_failure(work: Task<Result<()>>, cx: &Context<Self>) {
        cx.spawn(async move |this, cx| {
            if let Err(error) = work.await {
                log::error!("opening links here wasn't changed: {error:#}");
                let text = SYSTEM
                    .words("That didn't work. Try again.", "That didn't work. Your system kept its default browser.");
                let _ = this.update(cx, |_, cx| cx.emit(PageEvent::Notice(text.into())));
            }
        })
        .detach();
    }

    fn render_browsers(&self, theme: &Theme, window: &Window, cx: &Context<Self>) -> Div {
        let links = cx.global::<Links>();
        let browsers = links.browsers();
        let name = links.browser(cx).map_or(SharedString::default(), |browser| browser.name.clone().into());
        let chosen = links.browser(cx).and_then(|chosen| browsers.iter().position(|browser| browser.id == chosen.id));
        let choice = Choice {
            menu: BROWSER_MENU,
            names: || browsers.iter().map(|browser| browser.name.clone().into()).collect(),
            count: browsers.len(),
            chosen,
            name,
        };
        self.render_dropdown(choice, theme, window, cx, |index, cx| {
            if let Some(browser) = cx.global::<Links>().browsers().get(index).cloned() {
                Links::choose(browser, cx);
            }
        })
    }

    pub(super) fn render_dropdown(
        &self,
        choice: Choice<impl FnOnce() -> Vec<SharedString>>,
        theme: &Theme,
        window: &Window,
        cx: &Context<Self>,
        choose: impl Fn(usize, &mut Context<Self>) + 'static,
    ) -> Div {
        let Choice { menu: id, names, count, chosen, name } = choice;
        let choose = Rc::new(choose);
        let choose_by_key = choose.clone();
        let button = self
            .reachable(dropdown(id.1, "", theme), id.1, true)
            .flex_row_reverse()
            .child(div().flex_1().min_w_0().truncate().child(name))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.open_menu = (this.open_menu != Some(id)).then_some(id);
                cx.notify();
            }))
            .on_key_down(cx.listener(move |_, event: &KeyDownEvent, _, cx| {
                let step = match arrow_key(&event.keystroke.key, cx) {
                    _ if event.keystroke.modifiers.modified() => return,
                    "up" | "left" => -1,
                    "down" | "right" => 1,
                    _ => return,
                };
                cx.stop_propagation();
                let next = chosen.map_or(Some(0), |chosen| chosen.checked_add_signed(step));
                if let Some(next) = next.filter(|next| *next < count) {
                    choose_by_key(next, cx);
                }
            }));
        let menu = (self.open_menu == Some(id)).then(|| {
            let entries = names().into_iter().enumerate().map(|(index, name)| {
                let entry = menu_entry(index, name, Some(index) == chosen, theme);
                let choose = choose.clone();
                entry.on_click(cx.listener(move |this, _, _, cx| {
                    choose(index, cx);
                    this.close_menu(cx);
                }))
            });
            let this = cx.weak_entity();
            menu(entries.collect(), theme, window, move |_, cx| {
                let _ = this.update(cx, |this, cx| this.close_menu(cx));
            })
        });
        div().relative().flex_none().child(button).children(menu)
    }

    fn render_app_icons(&self, theme: &Theme, cx: &Context<Self>) -> Div {
        let chosen = cx.global::<Settings>().app_icon;
        let cards = AppIcon::ALL.map(|icon| {
            let is_chosen = icon == chosen;
            let (hover, pressed, ring) = (theme.chip_hover, theme.chip, theme.link);
            focusable(icon.name(), theme)
                .relative()
                .w(px(ICON_CARD))
                .py_4()
                .flex()
                .flex_col()
                .items_center()
                .gap_3()
                .rounded(px(12.0))
                .bg(theme.chip)
                .hover(move |style| style.bg(hover))
                .active(move |style| style.bg(pressed))
                .font_weight(FontWeight::MEDIUM)
                .child(icon.view(56.0))
                .child(icon.name())
                .child(div().absolute().inset_0().rounded(px(10.0)).border_2().with_spring(
                    "ring",
                    SpringAnimation::new(GLIDE).to(AnimationPhase::from(is_chosen)),
                    move |border, phase| border.border_color(ring.opacity(phase.clamp(0.0..=1.0).0)),
                ))
                .on_click(cx.listener(move |_, _, window, cx| icon.choose(window, cx)))
        });
        let (id, name, description) = APP_ICON;
        let group = div()
            .relative()
            .child(heading(name, Some(description), theme))
            .child(div().pt_1().flex().flex_wrap().gap_3().children(cards));
        self.marked(group, id, theme, cx)
    }
}
