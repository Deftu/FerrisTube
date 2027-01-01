use ferristube_account::{WINDOW_NEEDS, WINDOW_TAKES_PASSKEYS};
use ferristube_backend::{Word, word};
use ferristube_links_sys::Program;
use ferristube_streamer::Cover;
use gpui::prelude::*;
use gpui::{
    Animation, AnimationExt, Context, Direction, Div, ElementId, Entity, EventEmitter, FontWeight, ImageSource,
    KeyDownEvent, Point, Rgba, Role, ScrollHandle, SharedString, Stateful, Subscription, Window, div, img, px,
};

use crate::accounts::{AccountEvent, Accounts, Entry, Group, Trouble};
use crate::browser::open_in_browser;
use crate::create_menu::{CreateLink, create_links};
use crate::focus_scope::FocusScope;
use crate::focus_scroll::FocusScroll;
use crate::form::{reachable, reachable_text, switch_track};
use crate::icons::Icon;
use crate::motion::{GLIDE_TIME, Presence, SLIDE};
use crate::navigation::{PageEvent, Place};
use crate::popover::{Origin, card, popover};
use crate::preferences::{Choice, List, Preferences};
use crate::root::Root;
use crate::settings::Settings;
use crate::shortcuts::Shortcut;
use crate::shortcuts_dialog::ShortcutsDialog;
use crate::streamer::{Streamer, YOU, covers};
use crate::stretch::Stretch;
use crate::theme::{Appearance, Theme};
use crate::top_bar::{account_right, lacks_create, more_right};
use crate::watch_page::TOP_BAR;

const GOOGLE_ACCOUNT: &str = "https://myaccount.google.com/";
const STUDIO: &str = "https://studio.youtube.com/";
const PURCHASES: &str = "https://www.youtube.com/paid_memberships";
const YOUR_DATA: &str = "https://myaccount.google.com/yourdata/youtube";
const REPORT_HISTORY: &str = "https://www.youtube.com/reporthistory";
const HELP: &str = "https://support.google.com/youtube/";
const FEEDBACK: &str = "https://support.google.com/youtube/answer/4347644";
// The key context of every text field.
const TEXT_INPUT: &str = "TextInput";
const WIDTH: f32 = 300.0;
const TOP: f32 = TOP_BAR;
const MARGIN: f32 = 8.0;
const PHOTO: f32 = 40.0;
// Says that a row opens in the browser.
const MARK: f32 = 16.0;
const TURN_DISTANCE: f32 = 48.0;

pub struct AccountMenu {
    accounts: Entity<Accounts>,
    preferences: Entity<Preferences>,
    shortcuts: Entity<ShortcutsDialog>,
    presence: Presence,
    panel: Panel,
    // How many times the panel changed since the menu opened.
    turns: usize,
    size: Stretch,
    focus: FocusScope,
    scroll: ScrollHandle,
    focus_scroll: FocusScroll,
    escape: Option<Subscription>,
    _subscriptions: [Subscription; 4],
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Panel {
    Menu,
    Accounts,
    SignIn,
    Create,
    Appearance,
    Choices(List),
    Restricted,
}

impl EventEmitter<PageEvent> for AccountMenu {}

impl AccountMenu {
    pub fn new(accounts: Entity<Accounts>, cx: &mut Context<Self>) -> Self {
        let preferences = Preferences::start(cx);
        let shortcuts = cx.new(ShortcutsDialog::new);
        let subscriptions = [
            cx.observe(&accounts, |this, accounts, cx| {
                let accounts = accounts.read(cx);
                let is_over = !accounts.is_signing_in() && accounts.trouble().is_none();
                if this.panel == Panel::SignIn && this.presence.is_shown() && is_over {
                    this.close(cx);
                }
                this.size.start(cx);
                cx.notify();
            }),
            cx.observe(&preferences, |this, _, cx| {
                this.size.start(cx);
                cx.notify();
            }),
            Self::listen_for_shortcuts(cx),
            cx.subscribe(&accounts, |this, _, event, cx| match event {
                AccountEvent::Changed { .. } => {
                    this.close(cx);
                    this.preferences.update(cx, Preferences::forget);
                }
                AccountEvent::SignIn if this.panel == Panel::SignIn && this.presence.is_shown() => {}
                AccountEvent::SignIn => this.show(Panel::SignIn, cx),
                AccountEvent::Notice(_) => {}
            }),
        ];
        Self {
            accounts,
            preferences,
            shortcuts,
            presence: Presence::hidden(),
            panel: Panel::Menu,
            turns: 0,
            size: Stretch::default(),
            focus: FocusScope::new(cx),
            scroll: ScrollHandle::new(),
            focus_scroll: FocusScroll::default(),
            escape: None,
            _subscriptions: subscriptions,
        }
    }

    // Only called for a key that nothing else has used.
    fn listen_for_shortcuts(cx: &mut Context<Self>) -> Subscription {
        cx.observe_keystrokes(|this, event, window, cx| {
            let is_typing = event.context_stack.iter().any(|context| context.contains(TEXT_INPUT));
            let is_ours = || window.root::<Root>().flatten().is_some();
            if Shortcut::of(&event.keystroke) == Some(Shortcut::Shortcuts) && !is_typing && is_ours() {
                this.show_shortcuts(window, cx);
            }
        })
    }

    fn show_shortcuts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close(cx);
        self.shortcuts.update(cx, |shortcuts, cx| shortcuts.toggle(window, cx));
    }

    // For the button in the top bar.
    pub fn is_open(&self) -> bool {
        self.presence.is_shown()
    }

    pub fn toggle(&mut self, cx: &mut Context<Self>) {
        if self.presence.is_shown() {
            self.close(cx);
        } else if self.accounts.read(cx).is_signing_in() {
            self.show(Panel::SignIn, cx);
        } else if self.accounts.read(cx).is_signed_in() {
            self.toggle_menu(cx);
            self.accounts.update(cx, |accounts, cx| accounts.load(cx));
        } else {
            self.sign_in(cx);
        }
    }

    // For the three dots, which are there when nobody is signed in.
    pub fn toggle_menu(&mut self, cx: &mut Context<Self>) {
        if self.presence.is_shown() {
            self.close(cx);
        } else {
            self.show(Panel::Menu, cx);
            self.preferences.update(cx, Preferences::load);
        }
    }

    // Offers the saved accounts first.
    pub fn sign_in(&mut self, cx: &mut Context<Self>) {
        let accounts = self.accounts.read(cx);
        if accounts.is_signing_in() {
            self.show(Panel::SignIn, cx);
        } else if !accounts.groups.is_empty() {
            self.show(Panel::Accounts, cx);
        } else {
            self.accounts.update(cx, |accounts, cx| accounts.sign_in(cx));
        }
    }

    fn sign_in_with(&mut self, program: Option<Program>, cx: &mut Context<Self>) {
        self.accounts.update(cx, |accounts, cx| accounts.sign_in_with(program, cx));
    }

    fn show(&mut self, panel: Panel, cx: &mut Context<Self>) {
        let menu = cx.weak_entity();
        let escape = cx.intercept_keystrokes(move |event, _, cx| {
            if event.keystroke.key == "escape" {
                let _ = menu.update(cx, |menu, cx| menu.close(cx));
                cx.stop_propagation();
            }
        });
        self.escape = Some(escape);
        if self.presence.is_shown() {
            self.turns += 1;
            self.size.start(cx);
        } else {
            self.turns = 0;
            self.size.stop();
        }
        self.panel = panel;
        self.scroll.set_offset(Point::default());
        self.presence.set(true);
        cx.notify();
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        self.presence.set(false);
        self.escape = None;
        cx.notify();
    }

    fn go(&mut self, place: Place, cx: &mut Context<Self>) {
        self.close(cx);
        cx.emit(PageEvent::Go(place));
    }

    fn add_account(&mut self, cx: &mut Context<Self>) {
        self.close(cx);
        self.accounts.update(cx, |accounts, cx| accounts.sign_in(cx));
    }

    fn sign_out(&mut self, is_everyone: bool, cx: &mut Context<Self>) {
        self.close(cx);
        self.accounts.update(cx, |accounts, cx| accounts.sign_out(is_everyone, cx));
    }

    fn pick(&mut self, group: usize, entry: usize, cx: &mut Context<Self>) {
        let accounts = self.accounts.read(cx);
        let Some(group) = accounts.groups.get(group) else { return };
        let Some(entry) = group.entries.get(entry) else { return };
        if group.is_ended {
            self.add_account(cx);
        } else if entry.is_current {
            self.close(cx);
        } else {
            let (session, key) = (group.session, entry.key.clone());
            self.accounts.update(cx, |accounts, cx| accounts.switch(session, key, cx));
        }
    }

    fn choose(&mut self, list: List, index: usize, cx: &mut Context<Self>) {
        self.close(cx);
        self.preferences.update(cx, |preferences, cx| preferences.choose(list, index, cx));
    }

    fn external(
        id: &'static str,
        icon: Icon,
        label: impl Into<SharedString>,
        url: impl Into<SharedString>,
        theme: &Theme,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let url = url.into();
        let mark = Icon::External.view(MARK, theme.text_secondary);
        row(id, icon, label, theme).child(mark).on_click(cx.listener(move |this, _, _, cx| {
            this.close(cx);
            open_in_browser(&url, cx);
        }))
    }

    fn render_menu(&self, theme: &Theme, window: &Window, cx: &Context<Self>) -> Div {
        div()
            .when(self.accounts.read(cx).is_signed_in(), |menu| menu.child(self.render_account(theme, window, cx)))
            .when(!self.accounts.read(cx).is_signed_in(), |menu| {
                menu.pt_2().child(self.render_browser_way("Sign in with your browser", theme, cx)).child(line(theme))
            })
            .child(Self::external("your-data", Icon::YourData, "Your data in YouTube", YOUR_DATA, theme, cx))
            .children(self.render_choices(theme, cx))
            .child(
                row("shortcuts", Icon::Keyboard, "Keyboard shortcuts", theme)
                    .on_click(cx.listener(|this, _, window, cx| this.show_shortcuts(window, cx))),
            )
            .children(self.render_streamer_mode(theme, cx))
            .child(line(theme))
            .child(
                row("settings", Icon::SettingsOutline, word(Word::Settings, cx), theme)
                    .on_click(cx.listener(|this, _, _, cx| this.go(Place::Settings, cx))),
            )
            .child(Self::external(
                "report-history",
                Icon::ReportHistory,
                word(Word::ReportHistory, cx),
                REPORT_HISTORY,
                theme,
                cx,
            ))
            .child(line(theme))
            .child(Self::external("help", Icon::Help, "Help", HELP, theme, cx))
            .child(Self::external("feedback", Icon::Feedback, word(Word::Feedback, cx), FEEDBACK, theme, cx))
            .pb_2()
    }

    fn render_streamer_mode(&self, theme: &Theme, cx: &Context<Self>) -> Option<Stateful<Div>> {
        let streamer = cx.global::<Streamer>();
        let is_on = streamer.is_on();
        streamer.is_available().then(|| {
            row("streamer-mode", Icon::Streamer, "Streamer mode", theme)
                .role(Role::Switch)
                .child(switch_track(is_on, theme))
                .on_click(|_, _, cx| Streamer::toggle(cx))
        })
    }

    fn render_choices(&self, theme: &Theme, cx: &Context<Self>) -> [Stateful<Div>; 4] {
        let settings = cx.global::<Settings>();
        // Like the website, without the country of a language.
        let name = |list| -> SharedString {
            let name = self.preferences.read(cx).name(list, cx);
            name.split_once(" (").map_or(name.clone(), |(short, _)| short.to_owned().into())
        };
        let restricted = if settings.restricted_mode { "On" } else { "Off" };
        // It's where the person lives, unless they chose another one.
        let location = if covers(Cover::Account, cx) { SharedString::default() } else { name(List::Location) };
        [
            (Icon::DarkMode, "Appearance", settings.appearance.short_name().into(), Panel::Appearance),
            (Icon::Translate, "Display language", name(List::Language), Panel::Choices(List::Language)),
            (Icon::RestrictedMode, "Restricted Mode", restricted.into(), Panel::Restricted),
            (Icon::Website, "Location", location, Panel::Choices(List::Location)),
        ]
        .map(|(icon, label, value, panel)| {
            let (hover, pressed) = (theme.chip, theme.chip_hover);
            let label = div()
                .flex_none()
                .direction(Direction::LeftToRight)
                .flex()
                .child(label)
                .when(!value.is_empty(), |label| label.child(":"));
            row_base(label_id(panel), hover, pressed)
                .child(icon.view(24.0, theme.text))
                .child(
                    div().flex_1().min_w_0().flex().gap_1().child(label).child(div().min_w_0().truncate().child(value)),
                )
                .child(Icon::Forward.view(24.0, theme.text))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.show(panel, cx);
                    if matches!(panel, Panel::Choices(_)) {
                        this.preferences.update(cx, Preferences::load);
                    }
                }))
        })
    }

    fn render_create(&self, theme: &Theme, cx: &Context<Self>) -> Div {
        let channel = self.accounts.read(cx).current().and_then(|entry| entry.channel_id.clone());
        let links = create_links(channel);
        let links = links.map(|CreateLink { icon, label, url }| Self::external(label, icon, label, url, theme, cx));
        div().py_2().children(links)
    }

    fn render_appearance(&self, theme: &Theme, cx: &Context<Self>) -> Div {
        let chosen = cx.global::<Settings>().appearance;
        let options = Appearance::ALL.into_iter().enumerate().map(|(index, option)| {
            option_row(index, option.name().into(), option == chosen, theme)
                .on_click(cx.listener(move |_, _, _, cx| Preferences::set_appearance(option, cx)))
        });
        div().child(note("Setting applies to this device only", theme)).children(options).pb_2()
    }

    fn render_list(&self, list: List, theme: &Theme, cx: &Context<Self>) -> Div {
        let preferences = self.preferences.read(cx);
        let content = match list {
            List::Language => {
                div().child(note("Changes what YouTube sends. Most of FerrisTube's own text stays in English.", theme))
            }
            List::Location => div().pt_2(),
        };
        let Some(choices) = preferences.choices(list) else {
            if preferences.has_failed() {
                return content.child(note("The list didn't load.", theme)).child(
                    row("try-again", Icon::Replay, "Try again", theme)
                        .on_click(cx.listener(|this, _, _, cx| this.preferences.update(cx, Preferences::load))),
                );
            }
            return content.child(note("Loading...", theme)).pb_2();
        };
        let chosen = preferences.chosen(list, cx);
        let options = choices.iter().enumerate().map(|(index, Choice { name, .. })| {
            option_row(index, name.clone(), Some(index) == chosen, theme)
                .on_click(cx.listener(move |this, _, _, cx| this.choose(list, index, cx)))
        });
        content.children(options).pb_2()
    }

    fn render_restricted(&self, theme: &Theme, cx: &Context<Self>) -> Div {
        let is_on = cx.global::<Settings>().restricted_mode;
        let (hover, pressed) = (theme.chip, theme.chip_hover);
        div()
            .child(note(
                "This helps hide potentially mature videos. No filter is 100% accurate. Comments are hidden too.",
                theme,
            ))
            .child(note("This setting only applies to this device.", theme))
            .child(
                row_base("restricted-switch", hover, pressed)
                    .role(Role::Switch)
                    .child(div().flex_1().child("Activate Restricted Mode"))
                    .child(switch_track(is_on, theme))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.preferences.update(cx, |preferences, cx| preferences.set_restricted(!is_on, cx));
                    })),
            )
            .pb_2()
    }

    fn render_account(&self, theme: &Theme, window: &Window, cx: &Context<Self>) -> Div {
        let current = self.accounts.read(cx).current();
        let channel = current.and_then(|entry| entry.channel_id.clone());
        let is_hidden = covers(Cover::Account, cx);
        let shown = current.filter(|_| !is_hidden);
        let photo = shown.and_then(|entry| entry.photo.clone());
        let nobody = if is_hidden { YOU } else { "YouTube account" };
        let name = shown.map_or_else(|| nobody.into(), |entry| entry.name.clone());
        let handle = shown.and_then(|entry| entry.handle.clone());
        div()
            .child(
                div().p_4().flex().gap_4().child(render_photo(photo, PHOTO, theme)).child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .text_size(px(16.0))
                        .line_height(px(22.0))
                        .child(div().truncate().child(name))
                        .children(handle.map(|handle| div().truncate().child(handle)))
                        .children(channel.map(|id| {
                            reachable_text(div().id("your-channel"), theme.text)
                                .pt_2()
                                .text_size(px(14.0))
                                .text_color(theme.link)
                                .cursor_pointer()
                                .hover(|link| link.underline())
                                .child("View your channel")
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.go(Place::channel(&*id), cx);
                                }))
                        })),
                ),
            )
            .child(line(theme))
            .child(Self::external("google-account", Icon::Account, "Google Account", GOOGLE_ACCOUNT, theme, cx))
            .child(
                row("switch-account", Icon::SwitchAccount, "Switch account", theme)
                    .child(Icon::Forward.view(24.0, theme.text))
                    .on_click(cx.listener(|this, _, _, cx| this.show(Panel::Accounts, cx))),
            )
            .child(
                row("sign-out", Icon::SignOut, "Sign out", theme)
                    .on_click(cx.listener(|this, _, _, cx| this.sign_out(false, cx))),
            )
            .child(line(theme))
            .when(lacks_create(window, cx), |menu| {
                menu.child(
                    row("create", Icon::Add, "Create", theme)
                        .child(Icon::Forward.view(24.0, theme.text))
                        .on_click(cx.listener(|this, _, _, cx| this.show(Panel::Create, cx))),
                )
            })
            .child(Self::external("studio", Icon::YourVideos, "YouTube Studio", STUDIO, theme, cx))
            .child(Self::external("purchases", Icon::Purchases, "Purchases and memberships", PURCHASES, theme, cx))
    }

    fn render_accounts(&self, theme: &Theme, cx: &Context<Self>) -> Div {
        let accounts = self.accounts.read(cx);
        let (add, add_with_browser) = if accounts.is_signed_in() {
            ("Add account", "Add account with your browser")
        } else {
            ("Use another account", "Use your browser")
        };
        div()
            .children(
                accounts.groups.iter().enumerate().map(|(index, group)| self.render_group(index, group, theme, cx)),
            )
            .child(line(theme))
            .child(
                row("add-account", Icon::AddAccount, add, theme)
                    .on_click(cx.listener(|this, _, _, cx| this.add_account(cx))),
            )
            .child(self.render_browser_way(add_with_browser, theme, cx))
            .child(
                row("sign-out-all", Icon::SignOut, "Sign out of all accounts", theme)
                    .on_click(cx.listener(|this, _, _, cx| this.sign_out(true, cx))),
            )
            .pb_2()
    }

    fn render_browser_way(&self, label: &'static str, theme: &Theme, cx: &Context<Self>) -> Stateful<Div> {
        row("sign-in-with-browser", Icon::Website, label, theme)
            .on_click(cx.listener(|this, _, _, cx| this.sign_in_with(None, cx)))
    }

    fn render_sign_in(&self, theme: &Theme, cx: &Context<Self>) -> Div {
        let accounts = self.accounts.read(cx);
        let panel = div().pt_1().pb_2();
        if let Some(browser) = accounts.open_browser() {
            let name = &browser.name;
            return panel
                .child(words(format!("Sign in to Google in the {name} window that just opened."), theme))
                .when(accounts.lacks_window, |panel| {
                    panel.child(note(
                        "FerrisTube's own window needs WebKitGTK 4.1, which isn't on this computer.",
                        theme,
                    ))
                })
                .child(note(
                    "Passkeys, your phone and security keys work there. Once you're signed in, FerrisTube closes the \
                     window by itself.",
                    theme,
                ))
                .child(note(
                    "It's an empty copy of your browser, without your extensions and saved passwords. FerrisTube \
                     deletes it afterwards.",
                    theme,
                ))
                .child(line(theme))
                .child(
                    row("sign-in-done", Icon::Check, "I'm signed in", theme)
                        .on_click(cx.listener(|this, _, _, cx| this.accounts.read(cx).finish())),
                )
                .children(self.render_browsers(theme, cx))
                .child(self.render_cancel(theme, cx));
        }
        if accounts.is_window_open() {
            let passkeys = if WINDOW_TAKES_PASSKEYS {
                "If your passkey or security key doesn't work there, use your browser."
            } else {
                "Passkeys and security keys don't work there. Use your browser for them."
            };
            return panel
                .child(words("Sign in to Google in the window that just opened.".into(), theme))
                .child(note(passkeys, theme))
                .child(line(theme))
                .children(self.render_browsers(theme, cx))
                .child(self.render_cancel(theme, cx));
        }
        let (text, detail) = match accounts.trouble() {
            None => return panel.child(note("One moment...", theme)),
            Some(Trouble::ClosedEarly(browser)) => {
                let text = format!("{} was closed before you were signed in.", browser.name);
                (text, "Leave it open next time. It closes by itself once you're signed in.")
            }
            Some(Trouble::Failed(browser)) => (
                format!("Signing in with {} didn't work.", browser.name),
                "Portable browsers and those from an app store often can't open an empty copy of themselves.",
            ),
            Some(Trouble::NoBrowser) if accounts.lacks_window => {
                ("FerrisTube can't show the sign-in page yet.".into(), WINDOW_NEEDS)
            }
            Some(Trouble::NoBrowser) => {
                let default = accounts.programs.as_ref().and_then(|programs| programs.unusable_default.as_ref());
                let text = default.map_or_else(
                    || "FerrisTube found no browser it can use.".into(),
                    |name| format!("{name} can't be used to sign in here."),
                );
                (
                    text,
                    "It has to be based on Firefox or Chromium, like Zen, Chrome or Brave. Snaps and browsers from the \
                     Microsoft Store don't work. FerrisTube's own window works with a password.",
                )
            }
        };
        panel
            .child(words(text, theme))
            .child(note(detail, theme))
            .child(line(theme))
            .children(self.render_browsers(theme, cx))
            .child(
                row("sign-in-window", Icon::Account, "Use FerrisTube's window", theme).on_click(
                    cx.listener(|this, _, _, cx| this.accounts.update(cx, |accounts, cx| accounts.sign_in(cx))),
                ),
            )
    }

    // All that aren't open already.
    fn render_browsers(&self, theme: &Theme, cx: &Context<Self>) -> Vec<Stateful<Div>> {
        let accounts = self.accounts.read(cx);
        let others = accounts.usable().iter().filter(|program| accounts.open_browser() != Some(program));
        let rows = others.enumerate().map(|(index, program)| {
            let chosen = program.clone();
            row_base(("sign-in-browser", index), theme.chip, theme.chip_hover)
                .child(Icon::Website.view(24.0, theme.text))
                .child(div().flex_1().min_w_0().truncate().child(format!("Use {}", program.name)))
                .on_click(cx.listener(move |this, _, _, cx| this.sign_in_with(Some(chosen.clone()), cx)))
        });
        rows.collect()
    }

    fn render_cancel(&self, theme: &Theme, cx: &Context<Self>) -> Stateful<Div> {
        row("cancel-sign-in", Icon::Close, word(Word::Cancel, cx), theme)
            .on_click(cx.listener(|this, _, _, cx| this.accounts.update(cx, |accounts, cx| accounts.cancel(cx))))
    }

    fn render_group(&self, index: usize, group: &Group, theme: &Theme, cx: &Context<Self>) -> Stateful<Div> {
        div()
            .id(("google-account", index))
            .when(index > 0, |rows| rows.child(line(theme)))
            .children(group.email.clone().filter(|_| !covers(Cover::Account, cx)).map(|email| {
                div()
                    .px_4()
                    .pt_3()
                    .pb_1()
                    .text_size(px(12.0))
                    .text_color(theme.text_secondary)
                    .child(div().truncate().child(email))
            }))
            .children(group.entries.iter().enumerate().map(|(at, entry)| {
                let number =
                    self.accounts.read(cx).groups[..index].iter().map(|group| group.entries.len()).sum::<usize>();
                self.render_entry(group, entry, at, number + at + 1, theme, cx)
                    .on_click(cx.listener(move |this, _, _, cx| this.pick(index, at, cx)))
            }))
    }

    fn render_entry(
        &self,
        group: &Group,
        entry: &Entry,
        at: usize,
        // Among all accounts.
        number: usize,
        theme: &Theme,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let is_hidden = covers(Cover::Account, cx);
        let name = if is_hidden { format!("Account {number}").into() } else { entry.name.clone() };
        let photo = entry.photo.clone().filter(|_| !is_hidden);
        let handle = entry.handle.clone().filter(|_| !is_hidden);
        let (hover, pressed) = (theme.chip, theme.chip_hover);
        let small = |text: SharedString| div().truncate().text_size(px(12.0)).line_height(px(18.0)).child(text);
        let is_switching = self.accounts.read(cx).is_switching_to(group.session, entry.key.as_ref());
        let detail =
            if is_switching { Some("Switching...".into()) } else { entry.detail.clone().filter(|_| !is_hidden) };
        reachable(div().id(("account", at)), theme.text)
            .px_4()
            .py_2()
            .min_h(px(64.0))
            .flex()
            .items_center()
            .gap_4()
            .cursor_pointer()
            .hover(move |style| style.bg(hover))
            .active(move |style| style.bg(pressed))
            .child(render_photo(photo, PHOTO, theme))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_color(theme.text_secondary)
                    .child(
                        div().truncate().text_size(px(14.0)).line_height(px(20.0)).text_color(theme.text).child(name),
                    )
                    .map(|text| {
                        if group.is_ended {
                            text.child(small("Signed out by Google".into()))
                                .child(small("Sign in again".into()).text_color(theme.link))
                        } else {
                            text.children(handle.map(small)).children(detail.map(small))
                        }
                    }),
            )
            .when(entry.is_current, |row| row.child(Icon::Check.view(24.0, theme.text)))
    }

    fn render_title(&self, theme: &Theme, cx: &Context<Self>) -> Div {
        let has_back = match self.panel {
            Panel::SignIn => false,
            Panel::Accounts => self.accounts.read(cx).is_signed_in(),
            _ => true,
        };
        let title: SharedString = match self.panel {
            Panel::Accounts if has_back => "Accounts".into(),
            Panel::Accounts => "Choose an account".into(),
            Panel::SignIn => word(Word::SignIn, cx),
            Panel::Create => "Create".into(),
            Panel::Appearance => "Appearance".into(),
            Panel::Choices(List::Language) => "Choose your language".into(),
            Panel::Choices(List::Location) => "Choose your location".into(),
            Panel::Restricted => "Restricted Mode".into(),
            Panel::Menu => SharedString::default(),
        };
        let (hover, pressed) = (theme.chip, theme.chip_hover);
        div()
            .flex_none()
            .h(px(48.0))
            .px_2()
            .flex()
            .items_center()
            .gap_2()
            .border_b_1()
            .border_color(theme.outline)
            .text_size(px(16.0))
            .when(has_back, |title| {
                title.child(
                    reachable(div().id("back"), theme.text)
                        .size(px(40.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .cursor_pointer()
                        .hover(move |style| style.bg(hover))
                        .active(move |style| style.bg(pressed))
                        .child(Icon::Back.view(24.0, theme.text))
                        .on_click(cx.listener(|this, _, _, cx| this.show(Panel::Menu, cx))),
                )
            })
            .child(div().when(!has_back, |title| title.pl_2().font_weight(FontWeight::MEDIUM)).child(title))
    }
}

impl AccountMenu {
    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.focus.on_key(event, window, cx) {
            return;
        }
        match event.keystroke.key.as_str() {
            "down" => self.focus.step(false, window, cx),
            "up" => self.focus.step(true, window, cx),
            _ => return,
        }
        cx.stop_propagation();
    }
}

impl Render for AccountMenu {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.focus.follow(self.presence.is_shown().then_some(self.turns), window, cx);
        let Some(look) = self.presence.look(cx) else { return self.shortcuts.clone().into_any_element() };
        self.focus_scroll.follow(&self.scroll, window, cx);
        let theme = cx.global::<Theme>();
        let content = match self.panel {
            Panel::Menu => self.render_menu(theme, window, cx),
            Panel::Accounts => self.render_accounts(theme, cx),
            Panel::SignIn => self.render_sign_in(theme, cx),
            Panel::Create => self.render_create(theme, cx),
            Panel::Appearance => self.render_appearance(theme, cx),
            Panel::Choices(list) => self.render_list(list, theme, cx),
            Panel::Restricted => self.render_restricted(theme, cx),
        };
        let title = (self.panel != Panel::Menu).then(|| self.render_title(theme, cx));
        let view = window.viewport_size();
        let page = div()
            .relative()
            .max_h(view.height - px(TOP + MARGIN))
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded(px(12.0))
            .text_size(px(14.0))
            .children(title)
            .child(
                div()
                    .id(label_id(self.panel))
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .child(content),
            );
        let page = if self.turns == 0 {
            page.into_any_element()
        } else {
            let distance = if self.panel == Panel::Menu { -TURN_DISTANCE } else { TURN_DISTANCE };
            let turn = Animation::new(GLIDE_TIME).with_easing(|time| SLIDE.at(time));
            page.with_animation(("turn", self.turns), turn, move |page, time| {
                page.left(px(distance * (1.0 - time))).opacity(time)
            })
            .into_any_element()
        };
        let content = div()
            .occlude()
            .track_focus(&self.focus.focus)
            .tab_group()
            .on_key_down(cx.listener(Self::on_key))
            .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
            .child(self.size.view(page));
        let is_at_account =
            matches!(self.panel, Panel::Accounts | Panel::SignIn) || self.accounts.read(cx).is_signed_in();
        let right = if is_at_account { account_right(window, cx) } else { more_right(window, cx) };
        let menu = div().absolute().top(px(TOP)).right(px(right)).w(px(WIDTH)).child(popover(
            look,
            Origin::TOP_RIGHT,
            card(theme),
            content,
        ));
        // Around the menu, so that a click which closes it doesn't also press what is behind.
        div()
            .absolute()
            .top_0()
            .left_0()
            .w(view.width)
            .h(view.height)
            .when(!look.is_leaving, |around| {
                around.occlude().on_any_mouse_down(cx.listener(|this, _, window, cx| {
                    cx.stop_propagation();
                    window.prevent_default();
                    this.close(cx);
                }))
            })
            .child(menu)
            .child(self.shortcuts.clone())
            .into_any_element()
    }
}

// The icon shows until the photo has loaded.
pub fn render_photo(photo: Option<ImageSource>, size: f32, theme: &Theme) -> Div {
    div()
        .relative()
        .size(px(size))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .child(Icon::Account.view(size, theme.text))
        .children(photo.map(|photo| img(photo).absolute().top_0().left_0().size_full().rounded_full()))
}

fn row(id: &'static str, icon: Icon, label: impl Into<SharedString>, theme: &Theme) -> Stateful<Div> {
    let label = div().flex_1().child(label.into());
    row_base(id, theme.chip, theme.chip_hover).child(icon.view(24.0, theme.text)).child(label)
}

fn row_base(id: impl Into<ElementId>, hover: Rgba, pressed: Rgba) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(40.0))
        .px_4()
        .flex()
        .items_center()
        .gap_4()
        .cursor_pointer()
        .tab_index(0)
        .focus_visible(move |style| style.bg(pressed))
        .hover(move |style| style.bg(hover))
        .active(move |style| style.bg(pressed))
}

fn option_row(index: usize, name: SharedString, is_chosen: bool, theme: &Theme) -> Stateful<Div> {
    let check = div().size(px(24.0)).flex_none();
    row_base(("option", index), theme.chip, theme.chip_hover)
        .child(check.when(is_chosen, |check| check.child(Icon::Check.view(24.0, theme.text))))
        .child(div().flex_1().min_w_0().truncate().child(name))
}

fn note(text: &'static str, theme: &Theme) -> Div {
    div().px_4().pt_3().pb_1().text_size(px(12.0)).line_height(px(18.0)).text_color(theme.text_secondary).child(text)
}

fn words(text: String, theme: &Theme) -> Div {
    div().px_4().pt_3().line_height(px(20.0)).text_color(theme.text).child(text)
}

fn label_id(panel: Panel) -> &'static str {
    match panel {
        Panel::Menu => "account-menu",
        Panel::Accounts => "accounts",
        Panel::SignIn => "sign-in-panel",
        Panel::Create => "create-links",
        Panel::Appearance => "appearance",
        Panel::Choices(List::Language) => "language",
        Panel::Choices(List::Location) => "location",
        Panel::Restricted => "restricted-mode",
    }
}

fn line(theme: &Theme) -> Div {
    div().py_2().child(div().h(px(1.0)).bg(theme.outline))
}
