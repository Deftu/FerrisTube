use std::rc::Rc;
use std::time::Duration;

use ferristube_ui::icons::Icon;
use ferristube_ui::motion::Presence;
use ferristube_ui::theme::{Theme, black};
use gpui::prelude::*;
use gpui::{App, Context, FontWeight, ImageSource, Pixels, Role, ScrollHandle, SharedString, Window, div, px};

use crate::touch::{Finger, Pull};
use crate::video_row::avatar;

const OPEN: Duration = Duration::from_millis(250);
const CLOSE: Duration = Duration::from_millis(200);
const ENTRY: f32 = 48.0;
const HANDLE: f32 = 24.0;
const TITLE: f32 = 44.0;
const NOTE: f32 = 48.0;
const MARGIN: f32 = 8.0;
const WIDEST: f32 = 480.0;
// Of the screen's height. Longer lists scroll.
const TALLEST: f32 = 0.7;
// Pulled down this far, or thrown this fast in pixels per second, it goes away.
const LET_GO: f32 = 60.0;
const THROW: f32 = 600.0;

pub type Act = Rc<dyn Fn(&mut Window, &mut App)>;

#[derive(Clone)]
pub struct Entry {
    pub icon: Option<Icon>,
    pub name: SharedString,
    // In place of an icon. Whoever has no picture gets an empty circle.
    pub photo: Option<Option<ImageSource>>,
    // What it's set to.
    pub value: Option<SharedString>,
    pub act: Act,
}

#[derive(Clone, Default)]
pub struct Menu {
    pub title: Option<SharedString>,
    // Two lines at most, below the title.
    pub note: Option<SharedString>,
    pub entries: Vec<Entry>,
}

impl Entry {
    pub fn new(icon: Icon, name: impl Into<SharedString>, act: Act) -> Self {
        Self { icon: Some(icon), name: name.into(), photo: None, value: None, act }
    }

    pub fn person(name: impl Into<SharedString>, photo: Option<ImageSource>, act: Act) -> Self {
        Self { icon: None, name: name.into(), photo: Some(photo), value: None, act }
    }

    pub fn set_to(self, value: impl Into<SharedString>) -> Self {
        Self { value: Some(value.into()), ..self }
    }

    // One of several, with a mark if it's the one.
    pub fn choice(name: impl Into<SharedString>, is_chosen: bool, act: Act) -> Self {
        Self { icon: is_chosen.then_some(Icon::Check), name: name.into(), photo: None, value: None, act }
    }
}

// Comes up from below, over everything else.
pub struct Sheet {
    menu: Menu,
    presence: Presence,
    finger: Finger,
    scroll: ScrollHandle,
    pulled: Pixels,
}

impl Sheet {
    pub fn new() -> Self {
        Self {
            menu: Menu::default(),
            presence: Presence::hidden().lasting(OPEN, CLOSE),
            finger: Finger::default(),
            scroll: ScrollHandle::new(),
            pulled: px(0.0),
        }
    }

    pub fn open(&mut self, menu: Menu, cx: &mut Context<Self>) {
        self.menu = menu;
        self.scroll = ScrollHandle::new();
        self.pulled = px(0.0);
        self.presence.set(true);
        cx.notify();
    }

    pub fn close(&mut self, cx: &mut Context<Self>) {
        self.presence.set(false);
        cx.notify();
    }

    pub fn is_open(&self) -> bool {
        self.presence.is_shown()
    }

    // Follows the back gesture, from 0 to 1.
    pub fn lean(&mut self, share: f32, cx: &mut Context<Self>) {
        self.pulled = px(LET_GO * share);
        cx.notify();
    }

    fn on_pull(&mut self, pull: Pull, cx: &mut Context<Self>) {
        match pull {
            Pull::Down | Pull::Start(_) | Pull::Tap(_) | Pull::Lost => return,
            Pull::Move(way) => self.pulled = way.y.max(px(0.0)),
            Pull::End { way, speed } if way.y > px(LET_GO) || speed.y > THROW => self.presence.set(false),
            Pull::End { .. } => self.pulled = px(0.0),
        }
        cx.notify();
    }

    fn render_entry(&self, index: usize, entry: &Entry, theme: &Theme, cx: &Context<Self>) -> impl IntoElement + use<> {
        let act = entry.act.clone();
        let pressed = theme.chip;
        div()
            .id(index)
            .role(Role::MenuItem)
            .aria_label(entry.name.clone())
            .flex_none()
            .h(px(ENTRY))
            .px_4()
            .flex()
            .items_center()
            .gap_4()
            .active(move |entry| entry.bg(pressed))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.close(cx);
                act(window, cx);
            }))
            .child(match (entry.icon, &entry.photo) {
                (None, Some(photo)) => avatar(photo.clone(), 24.0, theme).into_any_element(),
                (Some(icon), _) => icon.view(24.0, theme.text).into_any_element(),
                (None, None) => div().flex_none().size(px(24.0)).into_any_element(),
            })
            .child(div().flex_1().min_w_0().truncate().text_size(px(16.0)).child(entry.name.clone()))
            .children(entry.value.clone().map(|value| {
                let value = div().max_w(px(180.0)).truncate().text_size(px(14.0)).child(value);
                value.text_color(theme.text_secondary)
            }))
    }
}

impl Render for Sheet {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = div().absolute().inset_0();
        let Some(look) = self.presence.look(cx) else { return page };
        look.follow(window);
        let theme = cx.global::<Theme>().clone();
        let safe = window.insets().safe_area;
        let space = window.viewport_size();
        let above = HANDLE + if self.menu.title.is_some() { TITLE } else { 0.0 };
        let above = above + if self.menu.note.is_some() { NOTE } else { 0.0 };
        let list = px(ENTRY * self.menu.entries.len() as f32 + MARGIN);
        let height = (list + px(above)).min(space.height * TALLEST);
        let width = (space.width - safe.left - safe.right - px(2.0 * MARGIN)).min(px(WIDEST));
        let hidden = (height + safe.bottom + px(MARGIN)) * (1.0 - look.value) + self.pulled;
        let this = cx.weak_entity();
        let entries = self.menu.entries.iter().enumerate();
        page.child(
            div()
                .id("shade")
                .role(Role::Button)
                .aria_label("Close")
                .absolute()
                .inset_0()
                .occlude()
                .bg(black(0.6 * look.value))
                .on_click(cx.listener(|this, _, _, cx| this.close(cx))),
        )
        .child(
            div()
                .absolute()
                .left((space.width - width) / 2.0)
                .w(width)
                .bottom(safe.bottom + px(MARGIN) - hidden)
                .h(height)
                .occlude()
                .overflow_hidden()
                .rounded(px(12.0))
                .bg(theme.menu)
                .flex()
                .flex_col()
                .child(
                    div()
                        .relative()
                        .flex_none()
                        .h(px(above))
                        .child(self.finger.area(move |pull, _, cx| {
                            let _ = this.update(cx, |this, cx| this.on_pull(pull, cx));
                        }))
                        .child(
                            div()
                                .h(px(HANDLE))
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(div().w(px(36.0)).h(px(4.0)).rounded_full().bg(theme.outline)),
                        )
                        .children(self.menu.title.clone().map(|title| {
                            div()
                                .h(px(TITLE))
                                .px_4()
                                .flex()
                                .items_center()
                                .text_size(px(18.0))
                                .font_weight(FontWeight::BOLD)
                                .child(div().min_w_0().truncate().child(title))
                        }))
                        .children(self.menu.note.clone().map(|note| {
                            div()
                                .h(px(NOTE))
                                .px_4()
                                .text_size(px(14.0))
                                .line_height(px(20.0))
                                .text_color(theme.text_secondary)
                                .line_clamp(2)
                                .child(note)
                        })),
                )
                .child(
                    div()
                        .id("entries")
                        .flex_1()
                        .min_h_0()
                        .pb(px(MARGIN))
                        .flex()
                        .flex_col()
                        .overflow_y_scroll()
                        .restrict_scroll_to_axis()
                        .track_scroll(&self.scroll)
                        .children(entries.map(|(index, entry)| self.render_entry(index, entry, &theme, cx))),
                ),
        )
    }
}
