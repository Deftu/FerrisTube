use ferristube_player::Status;
use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, FontWeight, MouseButton, Stateful, div, px, rgb, rgba};

use super::controls::{clock, pill};
use super::layout::Layout;
use super::view::PlayerView;
use crate::theme::{black, white};
use crate::tooltip::tooltip;

const DOT: f32 = 6.0;
const AT_EDGE: u32 = 0xe1002de6;
const BEHIND: u32 = 0x757575;
// Of the time over the progress bar.
const BUBBLE_TEXT: f32 = 13.0;
const BUBBLE_HEIGHT: f32 = 31.0;
const BUBBLE_SIDE: f32 = 16.0;
const DIGIT: f32 = 7.5;
const OVER_BAR: f32 = 26.0;

impl PlayerView {
    fn time_behind(&self, position: f64) -> Option<String> {
        let edge = self.status()?.live?.edge;
        Some(format!("-{}", clock(edge - position)))
    }

    pub(super) fn render_live_badge(&self, status: &Status, layout: &Layout, cx: &Context<Self>) -> AnyElement {
        let badge = self.live_badge(status, layout.pill - 8.0, layout.text, cx);
        pill("live", layout).px_1().child(badge.px_3()).into_any_element()
    }

    pub(super) fn render_mini_live_badge(&self, status: &Status, layout: &Layout, cx: &Context<Self>) -> Div {
        let badge = self.live_badge(status, 24.0, layout.text, cx);
        div().ml(px(-8.0)).flex().child(badge.px_2().when(self.is_pip(), InteractiveElement::occlude))
    }

    fn live_badge(&self, status: &Status, height: f32, text: f32, cx: &Context<Self>) -> Stateful<Div> {
        let is_at_edge =
            !self.progress.is_dragged() && status.live.as_ref().is_none_or(|live| live.is_at_edge || !live.can_seek);
        let is_premiere = self.content.as_ref().and_then(|content| content.player.live.as_ref());
        let label = if is_premiere.is_some_and(|live| live.is_premiere) { "Premiere" } else { "Live" };
        let time = if is_at_edge { None } else { self.time_behind(self.shown_position(status)) };
        div()
            .id("live-badge")
            .h(px(height))
            .flex()
            .flex_none()
            .items_center()
            .rounded_full()
            .text_size(px(text))
            .font_weight(FontWeight::MEDIUM)
            .whitespace_nowrap()
            .child(div().size(px(DOT)).mr(px(5.0)).rounded_full().bg(if is_at_edge {
                rgba(AT_EDGE)
            } else {
                rgb(BEHIND)
            }))
            .child(label)
            .children(time.map(|time| div().ml(px(8.0)).text_color(white(0.7)).child(time)))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                if !is_at_edge {
                    this.go_live(cx);
                }
            }))
            .when(!is_at_edge, |badge| {
                badge
                    .cursor_pointer()
                    .hover(|style| style.bg(white(0.1)))
                    .tooltip(tooltip("Skip ahead to live broadcast."))
            })
    }

    // Over the progress bar, where the pointer is.
    pub(super) fn render_time_behind(&self, position: f64, at: f32, width: f32) -> Option<Div> {
        let time = self.time_behind(position)?;
        let own = time.len() as f32 * DIGIT + 2.0 * BUBBLE_SIDE;
        Some(
            div()
                .absolute()
                .bottom(px(OVER_BAR))
                .left(px((at * width - own / 2.0).min(width - own).max(0.0)))
                .w(px(own))
                .h(px(BUBBLE_HEIGHT))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(self.backdrop(0.6))
                .text_size(px(BUBBLE_TEXT))
                .font_weight(FontWeight::MEDIUM)
                .whitespace_nowrap()
                .opacity(self.progress.growth.value())
                .child(time),
        )
    }

    pub(super) fn render_stall(&self) -> Div {
        div().absolute().top(px(20.0)).left_0().right_0().px_4().flex().justify_center().child(
            div()
                .min_h(px(32.0))
                .px_4()
                .py_1()
                .flex()
                .items_center()
                .rounded(px(16.0))
                .bg(black(0.6))
                .text_size(px(if self.is_small() { 12.0 } else { 14.0 }))
                .text_center()
                .child("The stream stopped for a moment. It'll carry on by itself."),
        )
    }
}
