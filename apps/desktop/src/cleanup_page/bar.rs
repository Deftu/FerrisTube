use gpui::prelude::*;
use gpui::{Context, Div, FontWeight, Stateful, Window, div, px, relative};

use super::cleaner::Cleaner;
use super::kind::Kind;
use super::table::Table;
use super::work::{Report, Work};
use crate::feed_view::list_width;
use crate::form::focusable;
use crate::motion::{GLIDE_TIME, SLIDE, Transition};
use crate::theme::Theme;

const HEIGHT: f32 = 64.0;
// Keeps "Stop" in its place while the numbers grow.
const WORK_TEXT: f32 = 250.0;

// Slides in below the list while something is selected, being changed or was just changed.
pub struct Bar {
    height: Transition,
}

impl Bar {
    pub fn new() -> Self {
        Self { height: Transition::at(0.0) }
    }
}

impl<K: Kind> Cleaner<K> {
    pub(super) fn render_bar(&mut self, theme: &Theme, window: &Window, cx: &Context<Self>) -> Option<Div> {
        let content = if let Some(work) = &self.work {
            Some(self.render_work(work, theme, cx))
        } else if let Some(report) = &self.report {
            Some(self.render_report(report, theme, cx))
        } else {
            (self.table.selected_count() > 0).then(|| self.render_selection(theme, cx))
        };
        self.bar.height.go(if content.is_some() { HEIGHT } else { 0.0 }, GLIDE_TIME, SLIDE);
        let is_moving = self.bar.height.is_running() && !cx.reduce_motion();
        if is_moving {
            window.request_animation_frame();
        }
        let height = match (is_moving, content.is_some()) {
            (true, _) => self.bar.height.value(),
            (false, true) => HEIGHT,
            (false, false) => return None,
        };
        let content = content.map(|content| {
            content.w(px(list_width(window, cx))).h(px(HEIGHT)).mx_auto().px_3().flex().items_center().gap_3()
        });
        let bar = div().flex_none().w_full().h(px(height)).overflow_hidden().border_t_1().border_color(theme.outline);
        Some(bar.bg(theme.background).children(content))
    }

    fn render_selection(&self, theme: &Theme, cx: &Context<Self>) -> Div {
        let can_change = self.can_change();
        let remove = button("remove", K::LIST.remove(), theme)
            .bg(if can_change { theme.inverse } else { theme.chip })
            .text_color(if can_change { theme.inverse_text } else { theme.text_secondary })
            .when(can_change, |button| {
                button
                    .hover(|style| style.opacity(0.85))
                    .on_click(cx.listener(|this, _, window, cx| this.ask_to_remove(window, cx)))
            });
        let hover = theme.chip;
        let clear = button("clear", "Clear", theme)
            .hover(move |style| style.bg(hover))
            .on_click(cx.listener(|this, _, _, cx| this.select(Table::clear, cx)));
        div()
            .child(div().min_w_0().truncate().child(self.selection().clone()))
            .child(remove)
            .child(clear)
            .when(!can_change, |bar| bar.child(note("Wait until the list is loaded", theme)))
    }

    fn render_work(&self, work: &Work, theme: &Theme, cx: &Context<Self>) -> Div {
        let hover = theme.chip_hover;
        let stop = button("stop", if work.is_stopping { "Stopping…" } else { "Stop" }, theme)
            .bg(theme.chip)
            .when(!work.is_stopping, |button| button.hover(move |style| style.bg(hover)))
            .on_click(cx.listener(|this, _, _, cx| this.stop_work(cx)));
        let share = work.done as f32 / work.total.max(1) as f32;
        let track = div().w(px(160.0)).h(px(4.0)).flex_none().rounded_full().bg(theme.chip_hover);
        div()
            .child(div().min_w(px(WORK_TEXT)).child(work.text.clone()))
            .child(track.child(div().h_full().w(relative(share)).rounded_full().bg(theme.link)))
            .child(stop)
    }

    fn render_report(&self, report: &Report, theme: &Theme, cx: &Context<Self>) -> Div {
        let hover = theme.chip_hover;
        let act = |id, label| button(id, label, theme).bg(theme.chip).hover(move |style| style.bg(hover));
        let reload = report.is_unsure().then(|| {
            act("reload-report", "Reload").on_click(cx.listener(|this, _, _, cx| {
                if this.can_change() {
                    this.reload(cx);
                }
            }))
        });
        let close = act("close-report", "OK").on_click(cx.listener(|this, _, _, cx| this.close_report(cx)));
        let text = div()
            .min_w_0()
            .line_clamp(2)
            .when(report.is_failure(), |text| text.font_weight(FontWeight::MEDIUM))
            .child(report.text.clone());
        div().child(text).children(reload).child(close)
    }
}

fn note(text: &'static str, theme: &Theme) -> Div {
    div().min_w_0().truncate().text_color(theme.text_secondary).child(text)
}

fn button(id: &'static str, label: &'static str, theme: &Theme) -> Stateful<Div> {
    focusable(id, theme)
        .h(px(36.0))
        .px_4()
        .flex()
        .items_center()
        .rounded_full()
        .font_weight(FontWeight::MEDIUM)
        .child(label)
}
