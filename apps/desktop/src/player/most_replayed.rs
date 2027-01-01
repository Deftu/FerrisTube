use ferristube_backend::{Word, word};
use ferristube_tidy::Part;
use gpui::prelude::*;
use gpui::{Context, Div, FontWeight, HoverListenerMode, MouseButton, Stateful, Window, div, px};

use super::progress::HEIGHT;
use super::view::PlayerView;
use crate::extensions::hides;
use crate::theme::{black, white};

// Or as much as its words need.
const WIDTH: f32 = 100.0;
const SIDE: f32 = 10.0;
const TEXT: f32 = 12.0;
// Between the bar, which it touches so that the pointer gets there, and the preview's time.
const TALL: f32 = 20.0;

impl PlayerView {
    pub(super) fn replayed_peak(&self) -> Option<f64> {
        self.facts.replays.as_ref()?.peak()
    }

    pub(super) fn go_to_most_replayed(&mut self, cx: &mut Context<Self>) {
        let Some(peak) = self.replayed_peak().filter(|_| !self.is_ad()) else { return };
        self.feedback.show_message(word(Word::MostReplayed, cx));
        self.seek(peak, cx);
    }

    // On the graph, at its highest part.
    pub(super) fn render_peak_label(
        &self,
        duration: f64,
        width: f32,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<Stateful<Div>> {
        if hides(Part::MostReplayed, cx) || self.progress.is_dragged() {
            return None;
        }
        let at = (self.replayed_peak()? / duration).clamp(0.0, 1.0) as f32;
        let label = word(Word::MostReplayed, cx);
        let mut run = window.text_style().to_run(label.len());
        run.font.weight = FontWeight::MEDIUM;
        let line = window.text_system().shape_line(label.clone(), px(TEXT), &[run], None);
        let own = WIDTH.max(f32::from(line.width).ceil() + 2.0 * SIDE);
        let left = (at * width - own / 2.0).min(width - own).max(0.0);
        Some(
            div()
                .id("most-replayed")
                .absolute()
                .bottom(px(HEIGHT))
                .left(px(left))
                .w(px(own))
                .h(px(TALL))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(self.backdrop(0.7))
                .hover(|style| style.bg(black(0.9)))
                .text_color(white(1.0))
                .text_size(px(TEXT))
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
                .child(label),
        )
    }
}
