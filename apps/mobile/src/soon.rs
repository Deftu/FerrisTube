use ferristube_ui::icons::Icon;
use ferristube_ui::theme::Theme;
use gpui::prelude::*;
use gpui::{FontWeight, SharedString, div, px};

// In the middle of a page that has nothing to list.
pub fn message(
    icon: Option<Icon>,
    title: SharedString,
    text: Option<SharedString>,
    theme: &Theme,
) -> impl IntoElement + use<> {
    div()
        .size_full()
        .px_8()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap_3()
        .text_center()
        .children(icon.map(|icon| icon.view(48.0, theme.text_secondary)))
        .child(div().w_full().text_size(px(18.0)).line_height(px(24.0)).font_weight(FontWeight::MEDIUM).child(title))
        .children(text.map(|text| {
            div().w_full().text_size(px(14.0)).line_height(px(20.0)).text_color(theme.text_secondary).child(text)
        }))
}
