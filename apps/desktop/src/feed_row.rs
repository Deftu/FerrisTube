use gpui::prelude::*;
use gpui::{Div, Stateful, div, px};

use crate::form::focusable;
use crate::icons::Icon;
use crate::theme::Theme;
use crate::tooltip::tooltip;

const GROUP: &str = "feed-row";

// A card in a list, with its X if there is one.
pub fn feed_row(card: Stateful<Div>, remove: Option<Stateful<Div>>, width: f32) -> Div {
    div().group(GROUP).relative().w(px(width)).mx_auto().flex().gap_1().child(card.flex_1().min_w_0()).children(remove)
}

pub fn remove_button(theme: &Theme) -> Stateful<Div> {
    let (hover, ring) = (theme.chip_hover, theme.text);
    focusable("remove", theme)
        .size(px(32.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .opacity(0.0)
        .group_hover(GROUP, |style| style.opacity(1.0))
        .focus_visible(move |style| style.opacity(1.0).border_color(ring))
        .hover(move |style| style.bg(hover))
        .tooltip(tooltip("Remove from watch history"))
        .child(Icon::Close.view(24.0, theme.text))
}
