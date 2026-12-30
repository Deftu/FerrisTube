use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    App, ClickEvent, Context, Div, EventEmitter, FontWeight, MouseButton, ObjectFit, SharedString, Stateful, Window,
    div, img, px,
};

use super::layout::Layout;
use super::view::{PlayerView, Shape, Stage};
use crate::form::focusable;
use crate::icons::Icon;
use crate::info_cards::InfoCards;
use crate::motion::{Presence, SLIDE, Transition};
use crate::theme::{black, white};
use crate::tooltip::tooltip;

const TOP: f32 = 8.0;
// From one button to the one below it.
const STEP: f32 = 49.0;
const SIZE: f32 = 30.0;
const ICON: f32 = 24.0;
const LABEL: f32 = 350.0;
const TEXT: f32 = 12.0;
// The teaser grows in full screen, the button doesn't.
const LARGE: f32 = 1.5;
const AVATAR: f32 = 22.0;
const CLOSE: f32 = 20.0;
const APPEAR_TIME: Duration = Duration::from_millis(250);
const VANISH_TIME: Duration = Duration::from_millis(330);
const GROW: Duration = Duration::from_millis(330);

// The player asks for the panel with the channel's cards.
pub struct OpenCards {
    pub is_by_keyboard: bool,
}

impl EventEmitter<OpenCards> for PlayerView {}

// The button in the corner, which now and then says what is behind it.
pub struct CardsButton {
    cards: Rc<InfoCards>,
    teaser: Option<usize>,
    // Closed by hand, so it stays away.
    dismissed: Option<usize>,
    shown: Presence,
    width: Transition,
}

impl Default for CardsButton {
    fn default() -> Self {
        Self::new(Rc::default())
    }
}

impl CardsButton {
    fn new(cards: Rc<InfoCards>) -> Self {
        let shown = Presence::hidden().lasting(APPEAR_TIME, VANISH_TIME);
        Self { cards, teaser: None, dismissed: None, shown, width: Transition::at(0.0) }
    }
}

impl PlayerView {
    pub fn set_cards(&mut self, cards: Rc<InfoCards>, cx: &mut Context<Self>) {
        self.cards = CardsButton::new(cards);
        cx.notify();
    }

    pub(super) fn has_cards_button(&self, cx: &App) -> bool {
        self.shape == Shape::Page
            && matches!(self.stage, Stage::Video)
            && !self.has_reported_end
            && self.cards.cards.are_on_player(cx)
    }

    // Where the page can have a button of its own in this corner.
    pub fn free_corner(&self, cx: &App) -> f32 {
        let is_broken = self.status().is_some_and(|status| status.error.is_some());
        if self.has_cards_button(cx) && !is_broken { TOP + STEP } else { TOP }
    }

    // How far down that button goes, with some room below it.
    pub fn corner_end(&self, cx: &App) -> f32 {
        self.free_corner(cx) + SIZE + TOP
    }

    pub fn corner_button(&self, id: &'static str, icon: Icon, label: SharedString) -> Stateful<Div> {
        focusable(id, &self.dark)
            .size(px(SIZE))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .bg(self.backdrop(0.6))
            .hover(|style| style.bg(black(0.8)))
            .aria_label(label.clone())
            .tooltip(tooltip(label))
            .child(icon.view(ICON, white(1.0)))
    }

    pub(super) fn due_teaser(&self, cx: &App) -> Option<usize> {
        if !self.has_cards_button(cx) {
            return None;
        }
        let status = self.status().filter(|status| status.error.is_none())?;
        self.cards.cards.teaser_at(status.position, cx).filter(|due| self.cards.dismissed != Some(*due))
    }

    pub(super) fn animate_teaser(&mut self, cx: &App) -> bool {
        let due = self.due_teaser(cx);
        let button = &mut self.cards;
        button.shown.set(due.is_some());
        if due.is_some() {
            button.teaser = due;
        }
        let width = if due.is_some() { 1.0 } else { 0.0 };
        if cx.reduce_motion() {
            button.width = Transition::at(width);
        } else {
            button.width.go(width, GROW, SLIDE);
        }
        button.width.is_running()
    }

    fn open_cards(&mut self, event: &ClickEvent, cx: &mut Context<Self>) {
        cx.stop_propagation();
        self.cards.dismissed = self.due_teaser(cx);
        cx.emit(OpenCards { is_by_keyboard: event.is_keyboard() });
        cx.notify();
    }

    pub(super) fn render_cards_button(
        &self,
        layout: &Layout,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<Stateful<Div>> {
        if !self.has_cards_button(cx) {
            return None;
        }
        let corner = |element: Stateful<Div>| {
            element
                .absolute()
                .top(px(TOP))
                .right(px(layout.side))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        };
        if let Some(teaser) = self.render_teaser(layout, window, cx) {
            return Some(corner(teaser));
        }
        let opacity = self.controls.value() * self.uncovered();
        let title = self.cards.cards.title()?.clone();
        (opacity > 0.0).then(|| {
            corner(self.corner_button("cards-button", Icon::Info, title))
                .opacity(opacity)
                .on_click(cx.listener(|this, event, _, cx| this.open_cards(event, cx)))
        })
    }

    fn render_teaser(&self, layout: &Layout, window: &Window, cx: &Context<Self>) -> Option<Stateful<Div>> {
        let look = self.cards.shown.look(cx)?;
        look.follow(window);
        let cards = &self.cards.cards;
        let teaser = cards.teaser(self.cards.teaser?)?;
        let scale = if window.is_fullscreen() { LARGE } else { 1.0 };
        let size = SIZE * scale;
        let room = (layout.width - 2.0 * layout.side).max(size);
        let widest = (size + LABEL * scale + (CLOSE + 10.0) * scale).min(room);
        let margin = (size - AVATAR) / 2.0;
        let start = match teaser.avatar.clone() {
            Some(avatar) => img(avatar)
                .flex_none()
                .size(px(AVATAR))
                .m(px(margin))
                .rounded_full()
                .object_fit(ObjectFit::Cover)
                .into_any_element(),
            None => div().p(px((size - ICON) / 2.0)).child(Icon::Info.view(ICON, white(1.0))).into_any_element(),
        };
        let close = div()
            .id("close-teaser")
            .flex_none()
            .w(px(CLOSE * scale))
            .h(px(size))
            .mx(px(5.0 * scale))
            .flex()
            .items_center()
            .justify_center()
            .opacity(0.7)
            .hover(|style| style.opacity(1.0))
            .child(Icon::Close.view(16.0 * scale, white(1.0)))
            .on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.cards.dismissed = this.cards.teaser;
                cx.notify();
            }));
        let label = div()
            .flex_1()
            .min_w_0()
            .truncate()
            .text_size(px(TEXT * scale.max(1.0)))
            .line_height(px(size))
            .font_weight(FontWeight::MEDIUM)
            .child(cards.teaser_text(teaser, cx));
        Some(
            focusable("cards-teaser", &self.dark)
                .border_0()
                .h(px(size))
                .max_w(px(size + (widest - size) * self.cards.width.value()))
                .flex()
                .items_center()
                .overflow_hidden()
                .rounded_full()
                .opacity(look.value)
                .bg(self.backdrop(0.6))
                .hover(|style| style.bg(self.backdrop(0.75)))
                .child(start)
                .child(label)
                .child(close)
                .on_click(cx.listener(|this, event, _, cx| this.open_cards(event, cx))),
        )
    }
}
