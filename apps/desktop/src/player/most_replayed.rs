use ferristube_tidy::Part;
use gpui::prelude::*;
use gpui::{Context, Div, FontWeight, HoverListenerMode, MouseButton, Stateful, div, px};

use super::progress::HEIGHT;
use super::view::PlayerView;
use crate::extensions::hides;
use crate::theme::{black, white};

const NAME: &str = "Most replayed";
const WIDTH: f32 = 100.0;
// Between the bar, which it touches so that the pointer gets there, and the preview's time.
const TALL: f32 = 20.0;

impl PlayerView {
    pub(super) fn replayed_peak(&self) -> Option<f64> {
        self.facts.replays.as_ref()?.peak()
    }

    pub(super) fn go_to_most_replayed(&mut self, cx: &mut Context<Self>) {
        let Some(peak) = self.replayed_peak().filter(|_| !self.is_ad()) else { return };
        self.feedback.show_message(NAME.into());
        self.seek(peak, cx);
    }

    // On the graph, at its highest part.
    pub(super) fn render_peak_label(&self, duration: f64, width: f32, cx: &Context<Self>) -> Option<Stateful<Div>> {
        if hides(Part::MostReplayed, cx) || self.progress.is_dragged() {
            return None;
        }
        let at = (self.replayed_peak()? / duration).clamp(0.0, 1.0) as f32;
        let left = (at * width - WIDTH / 2.0).min(width - WIDTH).max(0.0);
        Some(
            div()
                .id("most-replayed")
                .absolute()
                .bottom(px(HEIGHT))
                .left(px(left))
                .w(px(WIDTH))
                .h(px(TALL))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(self.backdrop(0.7))
                .hover(|style| style.bg(black(0.9)))
                .text_color(white(1.0))
                .text_size(px(12.0))
                .line_height(px(TALL))
                .font_weight(FontWeight::MEDIUM)
                .whitespace_nowrap()
                .occlude()
                .cursor_pointer()
                .hover_listener_mode(HoverListenerMode::InputModalityIndependent)
                .on_hover(cx.listener(|this, is_hovered: &bool, _, cx| {
                    this.progress.is_at_peak = *is_hovered;
                    cx.notify();
                }))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(|this, _, _, cx| {
                    cx.stop_propagation();
                    if let Some(peak) = this.replayed_peak() {
                        this.seek(peak, cx);
                    }
                }))
                .child(NAME),
        )
    }
}
