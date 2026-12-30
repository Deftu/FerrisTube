use std::cell::Cell;

use ferristube_innertube::Summary;
use gpui::prelude::*;
use gpui::{App, ClickEvent, Div, ElementId, FontWeight, SharedString, Window, div, px};

use crate::browser::open_in_browser;
use crate::form::focusable;
use crate::icons::Icon;
use crate::theme::Theme;

const ICON: f32 = 20.0;

// YouTube's AI summary of a video. It always says what it is, open or not.
pub struct SummaryBox {
    title: SharedString,
    text: SharedString,
    note: Option<SharedString>,
    help: Option<SharedString>,
    is_open: Cell<bool>,
}

impl From<Summary> for SummaryBox {
    fn from(summary: Summary) -> Self {
        Self {
            title: summary.title.into(),
            text: summary.text.into(),
            note: summary.note.map(Into::into),
            help: summary.help.map(Into::into),
            is_open: Cell::new(false),
        }
    }
}

impl SummaryBox {
    pub fn toggle(&self) {
        self.is_open.set(!self.is_open.get());
    }

    pub fn view(
        &self,
        id: impl Into<ElementId>,
        theme: &Theme,
        on_toggle: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Div {
        let is_open = self.is_open.get();
        let hover = theme.chip;
        let arrow = if is_open { Icon::ExpandLess } else { Icon::ExpandMore };
        let title = div()
            .flex()
            .items_center()
            .gap_2()
            .child(Icon::Summary.view(ICON, theme.text))
            .child(div().flex_1().min_w_0().truncate().font_weight(FontWeight::MEDIUM).child(self.title.clone()))
            .child(arrow.view(24.0, theme.text));
        let text = div().text_color(if is_open { theme.text } else { theme.text_secondary });
        let text = if is_open { text } else { text.truncate() };
        let toggle = focusable(id, theme)
            .aria_expanded(is_open)
            .w_full()
            .px(px(10.0))
            .py(px(6.0))
            .flex()
            .flex_col()
            .gap_1()
            .rounded(px(12.0))
            .hover(move |style| style.bg(hover))
            .child(title)
            .when(!is_open, |toggle| toggle.child(text.child(self.text.clone())))
            .on_click(move |event, window, cx| {
                cx.stop_propagation();
                on_toggle(event, window, cx);
            });
        div()
            .w_full()
            .rounded(px(12.0))
            .bg(theme.chip)
            .text_size(px(14.0))
            .line_height(px(20.0))
            .text_color(theme.text)
            .child(toggle)
            .when(is_open, |view| {
                let note = self.note.clone().map(|note| self.render_note(note, theme));
                view.child(
                    div().px_3().pb_3().flex().flex_col().items_start().gap_2().children(note).child(self.text.clone()),
                )
            })
    }

    fn render_note(&self, note: SharedString, theme: &Theme) -> impl IntoElement + use<> {
        let line = div().flex().items_center().gap_1().text_size(px(12.0)).line_height(px(18.0));
        let line = line.text_color(theme.text_secondary).child(note);
        match self.help.clone() {
            Some(url) => focusable("summary-help", theme)
                .mx(px(-2.0))
                .rounded(px(4.0))
                .hover(|style| style.underline())
                .child(line.child(Icon::External.view(14.0, theme.text_secondary)))
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    open_in_browser(&url, cx);
                })
                .into_any_element(),
            None => line.into_any_element(),
        }
    }
}
