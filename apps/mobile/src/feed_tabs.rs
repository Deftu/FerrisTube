use std::rc::Rc;

use ferristube_ui::theme::{BRAND, Theme};
use gpui::prelude::*;
use gpui::{
    App, Div, FontWeight, Hsla, Role, ScrollHandle, SharedString, Stateful, Window, div, linear_color_stop,
    linear_gradient, px, rgb,
};

use crate::letters::around;
use crate::press::Touchable;

// Measured in December 2026: a row of names below the top bar, the chosen one in a pill like glass.
const ROW: f32 = 48.0;
const PILL: f32 = 36.0;
const LETTERS: f32 = 16.0;
const SIDE: f32 = 16.0;
const INSIDE: f32 = 10.0;
const GLASS: f32 = 0.12;
const RIM: f32 = 0.08;
// Red, which comes from the top.
const TINT: u32 = 0xff3355;
const TINTED: f32 = 0.25;
const DOT: f32 = 6.0;

pub struct FeedTab {
    pub name: SharedString,
    pub has_news: bool,
}

pub fn feed_tabs_height() -> f32 {
    ROW - PILL + around(PILL, LETTERS)
}

pub fn feed_tabs(
    tabs: &[FeedTab],
    chosen: usize,
    scroll: &ScrollHandle,
    theme: &Theme,
    on_choose: impl Fn(usize, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let on_choose = Rc::new(on_choose);
    let tabs = tabs.iter().enumerate().map(|(index, tab)| {
        let on_choose = on_choose.clone();
        let is_chosen = index == chosen;
        let glass = Hsla::from(theme.text);
        let dot = tab
            .has_news
            .then(|| div().absolute().top(px(8.0)).right(px(3.0)).size(px(DOT)).rounded_full().bg(rgb(BRAND)));
        let pill = div()
            .id("pill")
            .relative()
            .flex_none()
            .h(px(around(PILL, LETTERS)))
            .px(px(INSIDE))
            .flex()
            .items_center()
            .rounded_full()
            .border_1()
            .border_color(glass.opacity(0.0))
            .when(is_chosen, |tab| {
                let (top, bottom) = (Hsla::from(rgb(TINT)).opacity(TINTED), glass.opacity(GLASS));
                let glassy = linear_gradient(180.0, linear_color_stop(top, 0.0), linear_color_stop(bottom, 0.7));
                tab.bg(glassy).border_color(glass.opacity(RIM))
            })
            .lights_up(theme)
            .child(tab.name.clone())
            .children(dot);
        // A finger can miss the pill, but not the row.
        div()
            .id(index)
            .role(Role::Tab)
            .aria_label(tab.name.clone())
            .aria_selected(is_chosen)
            .flex_none()
            .h_full()
            .flex()
            .items_center()
            .on_click(move |_, window, cx| on_choose(index, window, cx))
            .child(pill)
    });
    div()
        .id("feeds")
        .h(px(feed_tabs_height()))
        .w_full()
        .px(px(SIDE))
        .flex()
        .items_center()
        .text_size(px(LETTERS))
        .font_weight(FontWeight::MEDIUM)
        .overflow_x_scroll()
        .restrict_scroll_to_axis()
        .track_scroll(scroll)
        .children(tabs.collect::<Vec<_>>())
}
