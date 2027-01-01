use std::mem::{replace, take};
use std::time::{Duration, Instant};

use anyhow::Result;
use ferristube_account::Identity;
use ferristube_gpui_sys::bring_to_front;
use ferristube_innertube::{
    EditFailure, Notification, NotificationChoice, NotificationCommand, Notifications, Target, comment_params,
};
use ferristube_streamer::Cover;
use ferristube_tidy::Part;
use futures::StreamExt;
use futures::channel::mpsc::UnboundedReceiver;
use gpui::prelude::*;
use gpui::{
    AnyElement, AnyWindowHandle, App, ClickEvent, Context, Div, Empty, Entity, EventEmitter, FocusHandle, FontWeight,
    Global, ImageSource, KeyDownEvent, ListAlignment, ListState, ObjectFit, Pixels, Point, SharedString, Stateful,
    Subscription, Task, Window, div, img, list, px,
};
use log::Level;

use crate::backend::{Backend, unless_offline};
use crate::card_state::Turns;
use crate::cards::{avatar, failure, spinner};
use crate::context_menu::Action;
use crate::desktop_notifications::{DesktopNotifications, MORE as MORE_NOTIFICATIONS};
use crate::extensions::hides;
use crate::icons::Icon;
use crate::motion::Presence;
use crate::navigation::{PageEvent, Place};
use crate::page_menu::{MenuEntry, PageMenu};
use crate::popover::{Origin, card, popover};
use crate::settings::Settings;
use crate::streamer::{Streamer, covers, small_cover};
use crate::theme::Theme;
use crate::tooltip::tooltip;
use crate::top_bar::account_right;
use crate::watch_page::TOP_BAR;

const WIDTH: f32 = 480.0;
const TOP: f32 = TOP_BAR - 4.0;
const MARGIN: f32 = 8.0;
const TITLE: f32 = 48.0;
const MAX_HEIGHT: f32 = 640.0;
const AVATAR: f32 = 48.0;
const PICTURE: f32 = 86.0;
const DOT: f32 = 4.0;
const MORE: f32 = 32.0;
const OVERDRAW: f32 = 300.0;
const LOAD_AHEAD: usize = 4;
const SETTINGS_PAGE: &str = "https://www.youtube.com/account_notifications";
const SETTINGS_HINT: &str = "Settings (opens in browser)";
// YouTube is never asked for the count more often than this.
const PAUSE: Duration = Duration::from_secs(300);

// Set right before a video opens that a notification about a comment leads to.
pub struct OpenComment {
    pub video_id: String,
    pub params: String,
}

impl Global for OpenComment {}

pub fn want_comment(video_id: &str, comment: Option<&str>, cx: &mut App) {
    if let Some(params) = comment.and_then(comment_params) {
        cx.set_global(OpenComment { video_id: video_id.to_owned(), params });
    }
}

// The bell in the top bar, and the list below it.
pub struct NotificationsPanel {
    backend: Backend,
    who: Option<Identity>,
    // The new ones.
    count: u32,
    asked: Option<Instant>,
    count_load: Option<Task<()>>,
    // Runs while the window is in front, or all the time for the desktop's notifications.
    ticker: Option<Task<()>>,
    window: AnyWindowHandle,
    is_in_front: bool,
    desktop: DesktopNotifications,
    // Without it, nothing is asked yet.
    is_ready: bool,
    // Loads what is new for the desktop.
    look: Option<Task<()>>,
    clicks: Option<Task<()>>,
    presence: Presence,
    // The person wants to see the list though Streamer mode covers it.
    is_uncovered: bool,
    // Nothing pops up then.
    is_quiet: bool,
    sections: Vec<Option<SharedString>>,
    items: Vec<Item>,
    rows: Vec<Row>,
    list: ListState,
    message: Option<SharedString>,
    next: Option<String>,
    status: Status,
    load: Option<Task<()>>,
    // An item, and whether the keys are on its menu.
    cursor: Option<(usize, bool)>,
    // Or on the gear above the list.
    is_on_settings: bool,
    turns: Turns,
    menu: Entity<PageMenu>,
    focus: FocusHandle,
    // What had the focus before.
    back: Option<FocusHandle>,
    _subscriptions: [Subscription; 4],
}

struct Item {
    section: usize,
    text: SharedString,
    time: Option<SharedString>,
    avatar: Option<ImageSource>,
    picture: Option<ImageSource>,
    is_read: bool,
    is_hidden: bool,
    // Takes the text's place once nothing more like it comes.
    ended: Option<SharedString>,
    sent: Notification,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Row {
    Title(usize),
    Item(usize),
    End,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Status {
    Ready,
    Failed,
    MoreFailed,
}

impl EventEmitter<PageEvent> for NotificationsPanel {}

impl NotificationsPanel {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let activation = cx.observe_window_activation(window, |this, window, cx| {
            this.set_in_front(window.is_window_active(), cx);
        });
        let settings = cx.observe_global::<Settings>(Self::follow_settings);
        let streamer = cx.observe_global::<Streamer>(Self::follow_streamer);
        let quit = cx.on_app_quit(|this, _| {
            this.desktop.close();
            async {}
        });
        let desktop = DesktopNotifications::new(cx);
        let news = desktop.load();
        cx.spawn(async move |this, cx| {
            let news = news.await;
            let _ = this.update(cx, |this, cx| {
                let clicks = this.desktop.start(news, cx);
                this.listen(clicks, cx);
                this.is_ready = true;
                this.count = this.who.as_ref().map_or(0, |who| this.desktop.badge(who, 0));
                if this.desktop.is_on() && this.ticker.is_none() {
                    this.start_ticker(cx);
                }
                this.ask(cx);
                cx.notify();
            });
        })
        .detach();
        let mut this = Self {
            backend: cx.global::<Backend>().clone(),
            who: None,
            count: 0,
            asked: None,
            count_load: None,
            ticker: None,
            window: window.window_handle(),
            is_in_front: window.is_window_active(),
            desktop,
            is_ready: false,
            look: None,
            clicks: None,
            presence: Presence::hidden(),
            is_uncovered: false,
            is_quiet: covers(Cover::Notifications, cx),
            sections: Vec::new(),
            items: Vec::new(),
            rows: Vec::new(),
            list: ListState::new(0, ListAlignment::Top, px(OVERDRAW)),
            message: None,
            next: None,
            status: Status::Ready,
            load: None,
            cursor: None,
            is_on_settings: false,
            turns: Turns::default(),
            menu: cx.new(PageMenu::new),
            focus: cx.focus_handle(),
            back: None,
            _subscriptions: [activation, settings, streamer, quit],
        };
        // The menu would stay behind when its item scrolls away.
        this.list.set_scroll_handler(cx.listener(|this, _, window, cx| {
            if this.menu.read(cx).is_shown() {
                this.menu.update(cx, PageMenu::drop_entries);
                window.focus(&this.focus, cx);
            }
        }));
        this.forget(cx);
        this
    }

    pub fn count(&self) -> u32 {
        self.count
    }

    // For when someone else is signed in, or nobody.
    pub fn forget(&mut self, cx: &mut Context<Self>) {
        let who = self.backend.youtube.account().identity();
        if self.is_ready && who != self.who {
            self.desktop.change_account();
        }
        self.who = who;
        self.count = self.who.as_ref().map_or(0, |who| self.desktop.badge(who, 0));
        self.asked = None;
        self.count_load = None;
        self.look = None;
        self.presence.set(false);
        self.menu.update(cx, PageMenu::drop_entries);
        self.clear();
        self.turns = Turns::default();
        self.ask(cx);
        cx.notify();
    }

    fn set_in_front(&mut self, is_in_front: bool, cx: &mut Context<Self>) {
        self.is_in_front = is_in_front;
        if is_in_front {
            if !self.desktop.is_on() || self.ticker.is_none() {
                self.start_ticker(cx);
            }
            self.ask(cx);
        } else if !self.desktop.is_on() {
            self.ticker = None;
        }
    }

    fn follow_settings(&mut self, cx: &mut Context<Self>) {
        if !self.is_ready {
            return;
        }
        let was_on = self.desktop.is_on();
        let clicks = self.desktop.follow_settings(false, cx);
        self.listen(clicks, cx);
        match (was_on, self.desktop.is_on()) {
            (false, true) => {
                // What there is now is where the new ones start from.
                self.ask(cx);
                if self.ticker.is_none() {
                    self.start_ticker(cx);
                }
            }
            (true, false) => {
                self.look = None;
                if !self.is_in_front {
                    self.ticker = None;
                }
            }
            _ => {}
        }
    }

    fn follow_streamer(&mut self, cx: &mut Context<Self>) {
        let was_quiet = replace(&mut self.is_quiet, covers(Cover::Notifications, cx));
        if was_quiet == self.is_quiet {
            return;
        }
        if self.is_quiet {
            self.look = None;
            self.is_uncovered = false;
            self.presence.set(false);
            self.menu.update(cx, PageMenu::drop_entries);
        } else if self.is_ready && self.desktop.is_on() {
            // What came in the meantime.
            self.asked = None;
            self.ask(cx);
        }
        cx.notify();
    }

    fn listen(&mut self, clicks: Option<UnboundedReceiver<String>>, cx: &Context<Self>) {
        let Some(mut clicks) = clicks else { return };
        let window = self.window;
        self.clicks = Some(cx.spawn(async move |this, cx| {
            while let Some(id) = clicks.next().await {
                let _ = window.update(cx, |_, window, cx| this.update(cx, |this, cx| this.on_click(&id, window, cx)));
            }
        }));
    }

    fn start_ticker(&mut self, cx: &mut Context<Self>) {
        self.ticker = Some(cx.spawn(async move |this, cx| {
            while let Ok(wait) = this.read_with(cx, |this, _| this.wait()) {
                cx.background_executor().timer(wait).await;
                let asked = this.update(cx, |this, cx| {
                    if !this.desktop.is_on() || this.time_left().is_zero() {
                        this.ask(cx);
                    }
                });
                if asked.is_err() {
                    break;
                }
            }
        }));
    }

    fn wait(&self) -> Duration {
        if !self.desktop.is_on() {
            return PAUSE;
        }
        // It's over if nothing could be asked just now.
        Some(self.time_left()).filter(|left| !left.is_zero()).unwrap_or(PAUSE)
    }

    fn time_left(&self) -> Duration {
        self.asked.map_or(Duration::ZERO, |asked| self.desktop.pace().pause().saturating_sub(asked.elapsed()))
    }

    // Asks for the count, unless that was just now.
    fn ask(&mut self, cx: &mut Context<Self>) {
        let Some(who) = self.who.clone() else { return };
        if !self.is_ready || (self.desktop.is_on() && self.desktop.pace().is_stopped()) {
            return;
        }
        if self.presence.is_shown() || self.asked.is_some_and(|asked| asked.elapsed() < PAUSE) {
            return;
        }
        self.asked = Some(Instant::now());
        let youtube = self.backend.youtube.clone();
        let count = self.backend.run(async move { youtube.unseen_notifications(&who).await });
        self.count_load = Some(cx.spawn(async move |this, cx| {
            let count = count.await;
            let _ = this.update(cx, |this, cx| match count {
                Ok(count) => this.receive_count(count, cx),
                Err(error) => {
                    log::log!(unless_offline(&error, Level::Warn), "the count of notifications didn't load: {error:#}");
                    this.desktop.fail(&error);
                }
            });
        }));
    }

    fn receive_count(&mut self, count: u32, cx: &mut Context<Self>) {
        let Some(who) = self.who.clone() else { return };
        // Taken for old, they wouldn't show later.
        if self.is_quiet && self.desktop.is_on() {
            self.show_count(count, cx);
            return;
        }
        if self.desktop.count(&who, count, !self.is_in_front) {
            self.look(who, count, cx);
        } else {
            self.show_count(count, cx);
        }
    }

    // `count` is YouTube's.
    fn show_count(&mut self, count: u32, cx: &mut Context<Self>) {
        let count = self.who.as_ref().map_or(0, |who| self.desktop.badge(who, count));
        if self.count != count {
            self.count = count;
            cx.notify();
        }
    }

    // Shows what is new on the desktop. The bell keeps its number, because the person hasn't seen the list.
    fn look(&mut self, who: Identity, count: u32, cx: &mut Context<Self>) {
        let youtube = self.backend.youtube.clone();
        let asker = who.clone();
        let loaded = self.backend.run(async move { youtube.notifications(&asker).await });
        self.look = Some(cx.spawn(async move |this, cx| {
            let loaded = loaded.await;
            let prepared = this.update(cx, |this, cx| match loaded {
                Ok(list) => {
                    let new = this.desktop.look(&who, count, &list);
                    this.show_count(0, cx);
                    Some(this.desktop.prepare(new, list, cx))
                }
                Err(error) => {
                    log::log!(unless_offline(&error, Level::Warn), "the new notifications didn't load: {error:#}");
                    this.desktop.fail(&error);
                    this.show_count(count, cx);
                    None
                }
            });
            let Ok(Some(prepared)) = prepared else { return };
            let prepared = prepared.await;
            let _ = this.update(cx, |this, _| {
                // The bell shows it there.
                if !this.is_in_front && !this.is_quiet {
                    this.desktop.show(prepared);
                }
            });
        }));
    }

    // One of the desktop's notifications.
    fn on_click(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let sent = self.desktop.take(id);
        if (sent.is_none() && id != MORE_NOTIFICATIONS) || self.who.is_none() {
            return;
        }
        bring_to_front(window, cx);
        let place = sent.as_ref().and_then(|sent| Place::of(sent.target.as_ref()?));
        let is_fine = place.is_some_and(|place| place.has_player() || matches!(place, Place::Short(_)));
        if window.is_fullscreen() && !is_fine {
            window.toggle_fullscreen();
        }
        match sent {
            Some(sent) => {
                if self.presence.is_shown() {
                    self.close(window, cx);
                }
                self.follow(&sent, cx);
            }
            None if !self.presence.is_shown() => self.toggle(window, cx),
            None => {}
        }
    }

    pub fn is_open(&self) -> bool {
        self.presence.is_shown()
    }

    pub fn toggle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.presence.is_shown() {
            return self.close(window, cx);
        }
        if self.who.is_none() {
            return;
        }
        self.presence.set(true);
        self.is_uncovered = false;
        self.back = window.focused(cx);
        window.focus(&self.focus, cx);
        if self.is_covered() {
            // Loading them would tell YouTube that the person has seen them.
            self.clear();
            cx.notify();
            return;
        }
        self.reload(cx);
        // The first one there is once they have loaded.
        self.cursor = window.last_input_was_keyboard().then_some((0, false));
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.presence.set(false);
        if let Some(back) = self.back.take() {
            window.focus(&back, cx);
        }
        cx.notify();
    }

    fn clear(&mut self) {
        self.sections.clear();
        self.items.clear();
        self.rows.clear();
        self.list.reset(0);
        self.message = None;
        self.next = None;
        self.status = Status::Ready;
        self.load = None;
        self.cursor = None;
        self.is_on_settings = false;
    }

    // Seeing the list is what makes them seen.
    fn reload(&mut self, cx: &mut Context<Self>) {
        let Some(who) = self.who.clone() else { return };
        self.clear();
        self.count = 0;
        self.count_load = None;
        self.look = None;
        self.asked = Some(Instant::now());
        let youtube = self.backend.youtube.clone();
        let loaded = self.backend.run(async move { youtube.notifications(&who).await });
        self.receive_later(loaded, Status::Failed, cx);
    }

    fn load_more(&mut self, cx: &mut Context<Self>) {
        let Some((who, token)) = self.who.clone().zip(self.next.clone()).filter(|_| self.load.is_none()) else {
            return;
        };
        self.status = Status::Ready;
        let youtube = self.backend.youtube.clone();
        let loaded = self.backend.run(async move { youtube.more_notifications(&who, &token).await });
        self.receive_later(loaded, Status::MoreFailed, cx);
    }

    fn receive_later(
        &mut self,
        loaded: impl Future<Output = Result<Notifications>> + 'static,
        failure: Status,
        cx: &mut Context<Self>,
    ) {
        self.load = Some(cx.spawn(async move |this, cx| {
            let loaded = loaded.await;
            let _ = this.update(cx, |this, cx| {
                this.load = None;
                match loaded {
                    Ok(loaded) => {
                        if let Some(who) = this.who.as_ref().filter(|_| failure == Status::Failed) {
                            this.desktop.open(who, &loaded);
                        }
                        this.add(loaded);
                    }
                    Err(error) => {
                        log::log!(unless_offline(&error, Level::Error), "the notifications didn't load: {error:#}");
                        this.status = failure;
                    }
                }
                this.lay_out();
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn add(&mut self, loaded: Notifications) {
        let count = self.items.len();
        for section in loaded.sections {
            let title = section.title.map(SharedString::from);
            // More of the last section comes without its title.
            if self.sections.is_empty()
                || title.as_ref().is_some_and(|title| self.sections.last() != Some(&Some(title.clone())))
            {
                self.sections.push(title);
            }
            let section_index = self.sections.len() - 1;
            self.items.extend(section.items.into_iter().map(|sent| Item::new(section_index, sent)));
        }
        self.message = loaded.message.map(Into::into).or(self.message.take());
        // A page without anything new that still points to another one would load forever.
        self.next = loaded.next.filter(|_| self.items.len() > count);
    }

    fn lay_out(&mut self) {
        let old = take(&mut self.rows);
        let mut section = None;
        for (index, item) in self.items.iter().enumerate().filter(|(_, item)| !item.is_hidden) {
            if section != Some(item.section) {
                section = Some(item.section);
                if self.sections.get(item.section).is_some_and(Option::is_some) {
                    self.rows.push(Row::Title(item.section));
                }
            }
            self.rows.push(Row::Item(index));
        }
        if !self.rows.is_empty() {
            self.rows.push(Row::End);
        }
        // The end shows something else each time, so it's always new.
        let is_same = |(old, new): &(&Row, &Row)| old == new && **new != Row::End;
        let same = old.iter().zip(&self.rows).take_while(is_same).count();
        self.list.splice(same..old.len(), self.rows.len() - same);
    }

    fn open(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(item) = self.items.get_mut(index).filter(|item| item.ended.is_none()) else { return };
        item.is_read = true;
        let sent = item.sent.clone();
        self.close(window, cx);
        self.follow(&sent, cx);
    }

    fn follow(&self, sent: &Notification, cx: &mut Context<Self>) {
        let (opened, target, params) = (sent.opened.clone(), sent.target.clone(), sent.comment_params.clone());
        if let Some(command) = opened {
            self.send(command, cx, |_, result, _| {
                if let Err(failure) = result {
                    log::warn!("the notification still counts as unread: {failure}");
                }
            });
        }
        let Some(target) = target else { return };
        match Place::of(&target) {
            Some(place) => {
                if let (Place::Video { video_id, .. }, Some(params)) = (&place, params) {
                    cx.set_global(OpenComment { video_id: video_id.clone(), params });
                }
                cx.emit(PageEvent::Go(place));
            }
            None => {
                if let Target::Web(url) = target {
                    cx.emit(PageEvent::Act(Action::OpenInBrowser(url)));
                }
            }
        }
    }

    fn hide(&mut self, index: usize, choice: &NotificationChoice, cx: &mut Context<Self>) {
        self.set_hidden(index, true, cx);
        let round = self.round(index);
        self.send(choice.command.clone(), cx, move |this, result, cx| {
            let Err(failure) = result else { return };
            if this.round(index) == round {
                this.set_hidden(index, false, cx);
            }
            let notice = match failure {
                EditFailure::Refused(_) => "The notification wasn't hidden. Try again.",
                EditFailure::Unclear(_) => {
                    "YouTube didn't answer, so it's unclear whether the notification was hidden."
                }
            };
            cx.emit(PageEvent::Notice(notice.into()));
        });
    }

    fn opt_out(&mut self, index: usize, choice: &NotificationChoice, cx: &mut Context<Self>) {
        let done = choice.done.clone().unwrap_or_else(|| "You won't get these notifications any more.".into());
        self.set_ended(index, Some(done.into()), cx);
        let round = self.round(index);
        self.send(choice.command.clone(), cx, move |this, result, cx| {
            let Err(failure) = result else { return };
            if this.round(index) == round {
                this.set_ended(index, None, cx);
            }
            let notice = match failure {
                EditFailure::Refused(_) => "These notifications weren't turned off. Try again.",
                EditFailure::Unclear(_) => {
                    "YouTube didn't answer, so it's unclear whether these notifications were turned off."
                }
            };
            cx.emit(PageEvent::Notice(notice.into()));
        });
    }

    // The same as long as it's still about the same notification.
    fn round(&self, index: usize) -> Option<String> {
        self.items.get(index).map(|item| item.sent.id.clone())
    }

    fn set_hidden(&mut self, index: usize, is_hidden: bool, cx: &mut Context<Self>) {
        if let Some(item) = self.items.get_mut(index) {
            item.is_hidden = is_hidden;
        }
        self.lay_out();
        if self.cursor.is_some_and(|(cursor, _)| cursor == index) {
            self.move_cursor(true);
        }
        cx.notify();
    }

    fn set_ended(&mut self, index: usize, ended: Option<SharedString>, cx: &mut Context<Self>) {
        if let Some(item) = self.items.get_mut(index) {
            item.ended = ended;
        }
        // Its row may be another height now.
        if let Some(row) = self.rows.iter().position(|row| *row == Row::Item(index)) {
            self.list.splice(row..row + 1, 1);
        }
        cx.notify();
    }

    fn send(
        &self,
        command: NotificationCommand,
        cx: &Context<Self>,
        then: impl FnOnce(&mut Self, Result<(), EditFailure>, &mut Context<Self>) + 'static,
    ) {
        let Some(who) = self.who.clone() else { return };
        let mut turn = self.turns.take();
        let backend = self.backend.clone();
        cx.spawn(async move |this, cx| {
            turn.start().await;
            let youtube = backend.youtube.clone();
            let sent = backend.run(async move { Ok(youtube.change_notification(&who, &command).await) }).await;
            let result = sent.unwrap_or_else(|error| Err(EditFailure::Unclear(error)));
            if let Err(failure) = &result {
                log::warn!("a notification wasn't changed: {failure}");
            }
            let _ = this.update(cx, |this, cx| then(this, result, cx));
        })
        .detach();
    }

    fn open_menu(&mut self, index: usize, position: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(item) = self.items.get(index) else { return };
        let mut entries = Vec::new();
        if let Some(choice) = item.sent.hide.clone() {
            let this = cx.weak_entity();
            entries.push(MenuEntry::new(Icon::VisibilityOff, choice.label.clone(), move |_, cx| {
                let _ = this.update(cx, |this, cx| this.hide(index, &choice, cx));
            }));
        }
        if let Some(choice) = item.sent.opt_out.clone() {
            let this = cx.weak_entity();
            entries.push(MenuEntry::new(Icon::NotificationsOff, choice.label.clone(), move |_, cx| {
                let _ = this.update(cx, |this, cx| this.opt_out(index, &choice, cx));
            }));
        }
        self.menu.update(cx, |menu, cx| menu.open(position, entries, window, cx));
    }

    // To the next item that shows, or to the nearest one.
    fn move_cursor(&mut self, is_down: bool) {
        let shown = |row: &Row| if let Row::Item(index) = row { Some(*index) } else { None };
        let now = self.cursor.map(|(index, _)| index);
        let mut items = self.rows.iter().filter_map(shown);
        let next = match now {
            None => items.next(),
            Some(now) if is_down => items.find(|&index| index > now),
            Some(now) => items.take_while(|&index| index < now).last(),
        };
        let nearest = || self.rows.iter().filter_map(shown).min_by_key(|index| index.abs_diff(now.unwrap_or(0)));
        self.set_cursor(next.or_else(nearest));
    }

    fn set_cursor(&mut self, index: Option<usize>) {
        self.cursor = index.map(|index| (index, false));
        self.is_on_settings = false;
        let row = index.and_then(|index| self.rows.iter().position(|row| *row == Row::Item(index)));
        if let Some(row) = row {
            self.list.scroll_to_reveal_item(row);
        }
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_covered() {
            match event.keystroke.key.as_str() {
                "escape" => self.close(window, cx),
                "enter" | "space" => self.uncover(window, cx),
                _ => return,
            }
            return cx.stop_propagation();
        }
        let mut items = self.rows.iter().filter_map(|row| if let Row::Item(index) = row { Some(*index) } else { None });
        match event.keystroke.key.as_str() {
            "escape" => self.close(window, cx),
            "down" => self.move_cursor(true),
            "up" => self.move_cursor(false),
            "home" => {
                let first = items.next();
                self.set_cursor(first);
            }
            "end" => {
                let last = items.next_back();
                self.set_cursor(last);
            }
            // On from the item to its menu, to the settings, and to the item again.
            "tab" if self.is_on_settings => {
                self.is_on_settings = false;
                if self.cursor.is_none() {
                    self.move_cursor(true);
                }
            }
            "tab" if self.cursor.is_none_or(|(_, is_on_menu)| is_on_menu) => {
                if let Some((_, is_on_menu)) = &mut self.cursor {
                    *is_on_menu = false;
                }
                self.is_on_settings = true;
            }
            "enter" | "space" if self.is_on_settings => self.open_settings(window, cx),
            "tab" | "right" | "left" => match &mut self.cursor {
                Some((_, is_on_menu)) => *is_on_menu = !*is_on_menu,
                None => self.move_cursor(true),
            },
            "enter" | "space" => match self.cursor {
                Some((index, false)) => self.open(index, window, cx),
                Some((index, true)) => {
                    let row = self.rows.iter().position(|row| *row == Row::Item(index));
                    let bounds = row.and_then(|row| self.list.bounds_for_item(row));
                    if let Some(bounds) = bounds {
                        self.open_menu(index, bounds.center(), window, cx);
                    }
                }
                None if self.status == Status::Failed => self.reload(cx),
                None => {}
            },
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn render_row(&mut self, row: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let is_near_end = row + LOAD_AHEAD >= self.rows.len();
        if is_near_end && self.next.is_some() && self.load.is_none() && self.status == Status::Ready {
            self.load_more(cx);
        }
        let theme = cx.global::<Theme>();
        match self.rows.get(row) {
            Some(Row::Title(section)) => div()
                .w_full()
                .px_4()
                .pt_4()
                .pb_2()
                .when(row > 0, |title| title.border_t_1().border_color(theme.outline))
                .text_size(px(16.0))
                .line_height(px(22.0))
                .font_weight(FontWeight::MEDIUM)
                .children(self.sections.get(*section).cloned().flatten())
                .into_any_element(),
            Some(Row::Item(index)) => match self.items.get(*index) {
                Some(item) => self.render_item(*index, item, window, theme, cx).into_any_element(),
                None => Empty.into_any_element(),
            },
            Some(Row::End) if self.status == Status::MoreFailed => div()
                .py_4()
                .child(failure("More notifications didn't load.", theme, cx, Self::load_more))
                .into_any_element(),
            Some(Row::End) if self.next.is_some() || self.load.is_some() => {
                div().w_full().py_4().flex().justify_center().child(spinner(theme)).into_any_element()
            }
            _ => div().h(px(MARGIN)).into_any_element(),
        }
    }

    fn render_item(
        &self,
        index: usize,
        item: &Item,
        window: &Window,
        theme: &Theme,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let (hover, more_hover) = (theme.chip, theme.chip_hover);
        let is_here = !self.is_on_settings && window.last_input_was_keyboard();
        let at = self.cursor.filter(|(cursor, _)| *cursor == index && is_here);
        let has_menu = item.sent.hide.is_some() || item.sent.opt_out.is_some();
        let base = div().id(("notification", index)).w_full().py_2().pl_1().pr_2().flex().items_start();
        if let Some(ended) = &item.ended {
            let text = div().min_h(px(AVATAR)).flex().items_center().px_4().text_color(theme.text_secondary);
            return base.child(text.child(ended.clone()));
        }
        let picture = item.picture.clone().map(|source| {
            let picture = img(source).size_full().aspect_ratio(16.0 / 9.0).rounded(px(4.0));
            div()
                .w(px(PICTURE))
                .h(px(PICTURE * 9.0 / 16.0))
                .flex_none()
                .rounded(px(4.0))
                .bg(theme.chip)
                .child(picture.object_fit(ObjectFit::Cover))
        });
        let more = div()
            .id("notification-more")
            .size(px(MORE))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .cursor_pointer()
            .opacity(0.0)
            .group_hover("notification", |style| style.opacity(1.0))
            .when(at.is_some(), |more| more.opacity(1.0))
            .when(matches!(at, Some((_, true))), |more| more.border_2().border_color(theme.text))
            .hover(move |style| style.bg(more_hover))
            .child(Icon::More.view(24.0, theme.text))
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                cx.stop_propagation();
                this.open_menu(index, event.position(), window, cx);
            }));
        base.group("notification")
            .cursor_pointer()
            .hover(move |style| style.bg(hover))
            .when(at.is_some(), |row| row.bg(hover))
            .child(
                div()
                    .w(px(12.0))
                    .h(px(AVATAR))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(!item.is_read, |space| space.child(div().size(px(DOT)).rounded_full().bg(theme.link))),
            )
            .when(!hides(Part::ChannelPictures, cx), |row| row.child(avatar(item.avatar.as_ref(), AVATAR, theme)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .px_4()
                    .child(div().line_clamp(3).text_ellipsis().child(item.text.clone()))
                    .children(item.time.clone().map(|time| {
                        div()
                            .pt_1()
                            .text_size(px(12.0))
                            .line_height(px(18.0))
                            .text_color(theme.text_secondary)
                            .child(time)
                    })),
            )
            .children(picture)
            .child(div().w(px(MORE)).ml_1().flex_none().when(has_menu, |space| space.child(more)))
            .on_click(cx.listener(move |this, _, window, cx| this.open(index, window, cx)))
    }

    fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close(window, cx);
        cx.emit(PageEvent::Act(Action::OpenInBrowser(SETTINGS_PAGE.into())));
    }

    fn render_settings(&self, window: &Window, theme: &Theme, cx: &Context<Self>) -> Stateful<Div> {
        let hover = theme.chip;
        let is_here = self.is_on_settings && window.last_input_was_keyboard();
        div()
            .id("notification-settings")
            .size(px(40.0))
            .mr(px(-8.0))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .rounded_full()
            .cursor_pointer()
            .when(is_here, |gear| gear.border_2().border_color(theme.text))
            .hover(move |style| style.bg(hover))
            .aria_label(SETTINGS_HINT)
            .tooltip(tooltip(SETTINGS_HINT))
            .child(Icon::SettingsOutline.view(24.0, theme.text))
            .on_click(cx.listener(|this, _, window, cx| this.open_settings(window, cx)))
    }

    fn is_covered(&self) -> bool {
        self.is_quiet && !self.is_uncovered
    }

    fn uncover(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.is_uncovered = true;
        window.focus(&self.focus, cx);
        self.reload(cx);
    }

    fn render_content(&self, height: Pixels, theme: &Theme, cx: &Context<Self>) -> AnyElement {
        if self.is_covered() {
            let text = "Streamer mode is on, so your notifications are covered.";
            let on_show = cx.listener(|this, _: &ClickEvent, window, cx| this.uncover(window, cx));
            return small_cover("show-notifications", text, theme, on_show).into_any_element();
        }
        if !self.rows.is_empty() {
            return list(self.list.clone(), cx.processor(Self::render_row)).w_full().h(height).into_any_element();
        }
        let middle = div().w_full().h(height.min(px(320.0))).flex().items_center().justify_center().px_8();
        if self.load.is_some() {
            return middle.child(spinner(theme)).into_any_element();
        }
        if self.status != Status::Ready {
            return middle
                .child(failure("Your notifications didn't load.", theme, cx, Self::reload))
                .into_any_element();
        }
        let message = self.message.clone().unwrap_or_else(|| {
            "Your notifications live here. Subscribe to your favorite channels to hear about their latest videos."
                .into()
        });
        middle.child(div().min_w_0().text_center().text_color(theme.text_secondary).child(message)).into_any_element()
    }
}

impl Item {
    fn new(section: usize, sent: Notification) -> Self {
        Self {
            section,
            text: sent.text.clone().into(),
            time: sent.time.clone().map(Into::into),
            avatar: sent.avatar.clone().map(Into::into),
            picture: sent.picture.clone().map(Into::into),
            is_read: sent.is_read,
            is_hidden: false,
            ended: None,
            sent,
        }
    }
}

impl Render for NotificationsPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(look) = self.presence.look(cx) else { return Empty.into_any_element() };
        let theme = cx.global::<Theme>();
        let view = window.viewport_size();
        let height = (view.height - px(TOP + TITLE + 2.0 * MARGIN)).min(px(MAX_HEIGHT));
        let title = div()
            .h(px(TITLE))
            .px_4()
            .flex()
            .items_center()
            .border_b_1()
            .border_color(theme.outline)
            .text_size(px(16.0))
            .child(div().flex_1().child("Notifications"))
            .child(self.render_settings(window, theme, cx));
        let content = div()
            .occlude()
            .border_1()
            .rounded(px(12.0))
            .overflow_hidden()
            .text_size(px(14.0))
            .line_height(px(20.0))
            .text_color(theme.text)
            // The keys go on working after a click.
            .on_any_mouse_down(|_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
            .child(title)
            .child(self.render_content(height, theme, cx));
        let card = card(theme);
        let right = account_right(window, cx);
        let panel = div()
            .absolute()
            .top(px(TOP))
            .right(px(right + MARGIN))
            .w(px(WIDTH).min(view.width - px(right + 2.0 * MARGIN)))
            .child(popover(look, Origin::TOP_RIGHT, card, content));
        // Around the panel, so that a click which closes it doesn't also press what is behind.
        div()
            .absolute()
            .top_0()
            .left_0()
            .w(view.width)
            .h(view.height)
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
            .when(!look.is_leaving, |around| {
                around.occlude().on_any_mouse_down(cx.listener(|this, _, window, cx| {
                    cx.stop_propagation();
                    window.prevent_default();
                    this.close(window, cx);
                }))
            })
            .child(panel)
            .child(self.menu.clone())
            .into_any_element()
    }
}
