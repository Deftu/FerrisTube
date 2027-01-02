use std::rc::Rc;

use anyhow::Result;
use ferristube_backend::{Backend, Turns, unless_offline};
use ferristube_innertube::{EditFailure, Notification, NotificationChoice, NotificationCommand, Notifications, Target};
use ferristube_text as text;
use ferristube_ui::icons::Icon;
use ferristube_ui::theme::Theme;
use gpui::prelude::*;
use gpui::{
    AnyElement, App, Context, EventEmitter, FontWeight, ImageSource, ListAlignment, ListScrollEvent, ListState,
    ObjectFit, Role, SharedString, Task, Window, div, img, list, px,
};
use log::Level;

use crate::bell::failed;
use crate::destination::{Destination, PageEvent};
use crate::letters::{Grows, are_large};
use crate::press::Touchable;
use crate::sheet::{Entry, Menu};
use crate::small_row::waiting_small_row;
use crate::soon::{message, wide_button};
use crate::tabs::bar_height;
use crate::top_bar::title_bar;
use crate::video_row::{ASPECT, avatar};
use crate::wide::{ROWS, margin, page_insets};

const OVERDRAW: f32 = 600.0;
const EARLY: usize = 5;
// The small player mustn't cover the last one for good.
const LAST_SPACE: f32 = 140.0;
// Guessed.
const HEADING: f32 = 44.0;
const AVATAR: f32 = 40.0;
const PICTURE: f32 = 88.0;
const MORE: f32 = 40.0;
const DOT: f32 = 6.0;
const SIDE: f32 = 16.0;

// What YouTube wants the person to know.
pub struct NotificationsPage {
    backend: Backend,
    lines: Vec<Line>,
    // The last line is what comes after the others.
    list: ListState,
    message: Option<SharedString>,
    next: Option<String>,
    has_failed: bool,
    turns: Turns,
    load: Option<Task<()>>,
}

enum Line {
    Heading(SharedString),
    Item(Box<Item>),
}

struct Item {
    text: SharedString,
    time: Option<SharedString>,
    avatar: Option<ImageSource>,
    picture: Option<ImageSource>,
    is_read: bool,
    sent: Notification,
}

impl EventEmitter<PageEvent> for NotificationsPage {}

impl Item {
    fn new(sent: Notification) -> Self {
        Self {
            text: SharedString::from(&sent.text),
            time: sent.time.as_ref().map(Into::into),
            avatar: sent.avatar.clone().map(Into::into),
            picture: sent.picture.clone().map(Into::into),
            is_read: sent.is_read,
            sent,
        }
    }
}

impl NotificationsPage {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let list = ListState::new(1, ListAlignment::Top, px(OVERDRAW));
        let this = cx.weak_entity();
        list.set_scroll_handler(move |event: &ListScrollEvent, _, cx| {
            if event.visible_range.end + EARLY >= event.count {
                let _ = this.update(cx, |this, cx| {
                    if this.next.is_some() && !this.has_failed {
                        this.load(cx);
                    }
                });
            }
        });
        let mut this = Self {
            backend: cx.global::<Backend>().clone(),
            lines: Vec::new(),
            list,
            message: None,
            next: None,
            has_failed: false,
            turns: Turns::default(),
            load: None,
        };
        this.load(cx);
        this
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        let Some(who) = self.backend.youtube.account().identity().filter(|_| self.load.is_none()) else { return };
        self.has_failed = false;
        let (youtube, next) = (self.backend.youtube.clone(), self.next.clone());
        let found = self.backend.run(async move {
            match next {
                Some(token) => youtube.more_notifications(&who, &token).await,
                None => youtube.notifications(&who).await,
            }
        });
        self.load = Some(cx.spawn(async move |this, cx| {
            let found: Result<Notifications> = found.await;
            let _ = this.update(cx, |this, cx| {
                this.load = None;
                match found {
                    Ok(found) => this.add(found),
                    Err(error) => {
                        log::log!(unless_offline(&error, Level::Error), "the notifications didn't load: {error:#}");
                        this.has_failed = true;
                    }
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn add(&mut self, found: Notifications) {
        let old = self.lines.len();
        for section in found.sections {
            // More of the last section comes without its title, or with the same one.
            let last = self.lines.iter().rev().find_map(|line| match line {
                Line::Heading(title) => Some(title),
                Line::Item(_) => None,
            });
            let title = section.title.map(SharedString::from).filter(|title| last != Some(title));
            self.lines.extend(title.map(Line::Heading));
            self.lines.extend(section.items.into_iter().map(|sent| Line::Item(Box::new(Item::new(sent)))));
        }
        let added = self.lines.len() - old;
        self.list.splice(old..old, added);
        self.message = found.message.map(Into::into).or(self.message.take());
        // A page without anything new that still points to another one would load forever.
        self.next = found.next.filter(|_| added > 0);
    }

    fn find(&self, id: &str) -> Option<usize> {
        self.lines.iter().position(|line| matches!(line, Line::Item(item) if item.sent.id == id))
    }

    fn open(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(Line::Item(item)) = self.lines.get_mut(index) else { return };
        item.is_read = true;
        let sent = &item.sent;
        let to = match &sent.target {
            Some(Target::Video { video_id, start }) => Some(Destination::Video {
                id: video_id.clone(),
                start: *start,
                playlist: None,
                comment: sent.comment_params.clone(),
            }),
            target => target.as_ref().map(Destination::of),
        };
        if let Some(command) = sent.opened.clone() {
            self.send(command, cx, |_, _, _| {});
        }
        if let Some(to) = to {
            cx.emit(PageEvent::Go(to));
        }
        cx.notify();
    }

    fn send(
        &self,
        command: NotificationCommand,
        cx: &Context<Self>,
        then: impl FnOnce(&mut Self, EditFailure, &mut Context<Self>) + 'static,
    ) {
        let Some(who) = self.backend.youtube.account().identity() else { return };
        let (mut turn, backend) = (self.turns.take(), self.backend.clone());
        cx.spawn(async move |this, cx| {
            turn.start().await;
            let youtube = backend.youtube.clone();
            let sent = backend.run(async move { Ok(youtube.change_notification(&who, &command).await) }).await;
            if let Err(failure) = sent.unwrap_or_else(|error| Err(EditFailure::Unclear(error))) {
                log::warn!("a notification wasn't changed: {failure}");
                let _ = this.update(cx, |this, cx| then(this, failure, cx));
            }
        })
        .detach();
    }

    // It goes away at once, and comes back if YouTube refuses.
    fn dismiss(&mut self, id: &str, choice: &NotificationChoice, cx: &mut Context<Self>) {
        let Some(index) = self.find(id) else { return };
        let gone = self.lines.remove(index);
        self.list.splice(index..index + 1, 0);
        if let Some(done) = choice.done.clone() {
            cx.emit(PageEvent::Say(done.into()));
        }
        self.send(choice.command.clone(), cx, move |this, failure, cx| {
            let index = index.min(this.lines.len());
            this.lines.insert(index, gone);
            this.list.splice(index..index, 1);
            cx.emit(PageEvent::Say(failed(&failure)));
            cx.notify();
        });
        cx.notify();
    }

    fn offer(&self, index: usize, cx: &mut Context<Self>) {
        let Some(Line::Item(item)) = self.lines.get(index) else { return };
        let entry = |icon: Icon, choice: &NotificationChoice| {
            let (this, id, choice) = (cx.weak_entity(), item.sent.id.clone(), choice.clone());
            let label = choice.label.clone();
            let act = move |_: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |this, cx| this.dismiss(&id, &choice, cx));
            };
            Entry::new(icon, label, Rc::new(act))
        };
        let hide = item.sent.hide.as_ref().map(|choice| entry(Icon::VisibilityOff, choice));
        let opt_out = item.sent.opt_out.as_ref().map(|choice| entry(Icon::NotificationsOff, choice));
        let entries = hide.into_iter().chain(opt_out).collect();
        cx.emit(PageEvent::Menu(Menu { entries, ..Menu::default() }));
    }

    fn render_item(index: usize, item: &Item, theme: &Theme, cx: &Context<Self>) -> AnyElement {
        let has_menu = item.sent.hide.is_some() || item.sent.opt_out.is_some();
        let dot = (!item.is_read).then(|| {
            let dot = div().absolute().left(px((SIDE - DOT) / 2.0)).top(px(8.0 + (AVATAR - DOT) / 2.0));
            dot.size(px(DOT)).rounded_full().bg(theme.link)
        });
        // Large letters need its room.
        let picture = item.picture.clone().filter(|_| !are_large()).map(|picture| {
            let picture = img(picture).size_full().rounded(px(6.0)).object_fit(ObjectFit::Cover);
            div()
                .flex_none()
                .w(px(PICTURE))
                .h(px(PICTURE / ASPECT))
                .rounded(px(6.0))
                .overflow_hidden()
                .bg(theme.chip)
                .child(picture)
        });
        let more = has_menu.then(|| {
            div()
                .id("more")
                .role(Role::Button)
                .aria_label(text::common::MORE.get())
                .flex_none()
                .size(px(MORE))
                .mt(px(-8.0))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .lights_up(theme)
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.offer(index, cx);
                }))
                .child(Icon::More.view(20.0, theme.text))
        });
        div()
            .id(("notification", index))
            .role(Role::Button)
            .aria_label(item.text.clone())
            .relative()
            .w_full()
            .pl(px(SIDE))
            .py_2()
            .flex()
            .gap_3()
            .when(!has_menu, |row| row.pr(px(SIDE)))
            .ripples(theme)
            .on_click(cx.listener(move |this, _, _, cx| this.open(index, cx)))
            .children(dot)
            .child(avatar(item.avatar.clone(), AVATAR, theme))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(14.0))
                    .line_height(px(19.0))
                    .child(div().line_clamp(if are_large() { 6 } else { 3 }).text_ellipsis().child(item.text.clone()))
                    .children(item.time.clone().map(|time| {
                        div()
                            .pt_1()
                            .text_size(px(12.0))
                            .line_height(px(16.0))
                            .text_color(theme.text_secondary)
                            .child(time)
                    })),
            )
            .children(picture)
            .children(more)
            .into_any_element()
    }

    fn render_line(&self, index: usize, cx: &Context<Self>) -> AnyElement {
        let theme = cx.global::<Theme>();
        match self.lines.get(index) {
            Some(Line::Heading(title)) => {
                let title = div().truncate().text_size(px(16.0)).font_weight(FontWeight::BOLD).child(title.clone());
                div().tall(HEADING).px(px(SIDE)).flex().items_center().child(title).into_any_element()
            }
            Some(Line::Item(item)) => Self::render_item(index, item, theme, cx),
            None => self.render_end(theme, cx),
        }
    }

    fn render_end(&self, theme: &Theme, cx: &Context<Self>) -> AnyElement {
        let end = div().w_full().pb(px(LAST_SPACE));
        if self.has_failed {
            let again = wide_button("try-again", text::common::TRY_AGAIN.get(), theme);
            let again = again.on_click(cx.listener(|this, _, _, cx| this.load(cx)));
            return end
                .p_6()
                .flex()
                .flex_col()
                .items_center()
                .gap_4()
                .child(text::common::NOT_LOADED.get())
                .child(again)
                .into_any_element();
        }
        let count = match (self.lines.is_empty(), self.load.is_some() || self.next.is_some()) {
            (true, true) => 6,
            (false, true) => 1,
            _ => 0,
        };
        end.children((0..count).map(|_| waiting_small_row(theme))).into_any_element()
    }
}

impl Render for NotificationsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let safe = page_insets(window);
        let theme = cx.global::<Theme>().clone();
        let leaver = cx.weak_entity();
        let bar = title_bar(text::notifications::TITLE.get().into(), &theme, move |_, cx| {
            let _ = leaver.update(cx, |_, cx| cx.emit(PageEvent::Leave));
        });
        let is_empty = self.lines.is_empty() && self.load.is_none() && !self.has_failed;
        let body = if is_empty {
            let text = self.message.clone().unwrap_or(text::common::NOTHING_NEW.get().into());
            message(Some(Icon::Notifications), text, None, &theme).pb(bar_height(window)).into_any_element()
        } else {
            let lines = cx.processor(|this, index: usize, _, cx| this.render_line(index, cx));
            list(self.list.clone(), lines)
                .size_full()
                .px(margin(ROWS, window))
                .pb(bar_height(window))
                .into_any_element()
        };
        div()
            .size_full()
            .pt(safe.top)
            .pl(safe.left)
            .pr(safe.right)
            .flex()
            .flex_col()
            .bg(theme.background)
            .child(bar)
            .child(div().flex_1().min_h_0().w_full().child(body))
    }
}
