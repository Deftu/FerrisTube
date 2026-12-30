use gpui::prelude::*;
use gpui::{App, ClickEvent, Div, ElementId, FontWeight, SharedString, Window, div, px};

use crate::buttons::strong;
use crate::icons::Icon;
use crate::theme::Theme;

const WIDTH: f32 = 400.0;

// Stands in for a page until the person clicks "Show".
pub fn cover_panel(
    id: impl Into<ElementId>,
    title: impl Into<SharedString>,
    text: impl Into<SharedString>,
    theme: &Theme,
    on_show: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Div {
    div().size_full().flex().items_center().justify_center().p_6().bg(theme.background).child(
        div()
            .max_w(px(WIDTH))
            .flex()
            .flex_col()
            .items_center()
            .text_center()
            .text_size(px(14.0))
            .line_height(px(20.0))
            .child(Icon::Streamer.view(48.0, theme.text_secondary))
            .child(
                div()
                    .mt_4()
                    .text_size(px(20.0))
                    .line_height(px(28.0))
                    .font_weight(FontWeight::MEDIUM)
                    .child(title.into()),
            )
            .child(div().mt_1().text_color(theme.text_secondary).child(text.into()))
            .child(strong(id, theme).mt_5().child("Show").on_click(on_show)),
    )
}

// The same for a menu or a list beside something else.
pub fn small_cover(
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    theme: &Theme,
    on_show: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Div {
    div()
        .w_full()
        .px_4()
        .py_6()
        .flex()
        .flex_col()
        .items_center()
        .gap_3()
        .text_center()
        .text_size(px(14.0))
        .line_height(px(20.0))
        .text_color(theme.text_secondary)
        .child(Icon::Streamer.view(32.0, theme.text_secondary))
        .child(text.into())
        .child(strong(id, theme).child("Show").on_click(on_show))
}
