use std::rc::Rc;

use ferristube_ui::icons::Icon;
use ferristube_ui::theme::{BRAND, Theme, white};
use gpui::prelude::*;
use gpui::{
    App, Div, FontWeight, Role, ScrollHandle, SharedString, Stateful, Window, div, linear_color_stop, linear_gradient,
    px, rgb,
};

use crate::video::Video;
use crate::video_row::thumbnail;

const HEADING: f32 = 48.0;
const SIDE: f32 = 12.0;
const GAP: f32 = 8.0;
const WIDTH: f32 = 160.0;
const HEIGHT: f32 = WIDTH * 16.0 / 9.0;
const SHADE: f32 = 80.0;
pub const SHELF: f32 = HEADING + HEIGHT + 24.0;

pub struct Shelf {
    pub title: SharedString,
    pub shorts: Vec<Rc<Video>>,
    pub scroll: ScrollHandle,
}

impl Shelf {
    pub fn view(
        &self,
        index: usize,
        theme: &Theme,
        on_open: impl Fn(&Rc<Video>, &mut Window, &mut App) + 'static,
    ) -> Stateful<Div> {
        let on_open = Rc::new(on_open);
        let shorts = self.shorts.iter().enumerate().map(|(place, short)| {
            let (on_open, opened) = (on_open.clone(), short.clone());
            let words = div()
                .absolute()
                .left_0()
                .bottom_0()
                .w_full()
                .h(px(SHADE))
                .p_2()
                .flex()
                .flex_col()
                .justify_end()
                .rounded_b(px(SIDE))
                .bg(linear_gradient(
                    180.0,
                    linear_color_stop(gpui::black().opacity(0.0), 0.0),
                    linear_color_stop(gpui::black().opacity(0.7), 1.0),
                ))
                .text_color(white(1.0))
                .child(
                    div()
                        .text_size(px(14.0))
                        .line_height(px(18.0))
                        .font_weight(FontWeight::MEDIUM)
                        .line_clamp(2)
                        .text_ellipsis()
                        .child(short.title.clone()),
                )
                .child(div().text_size(px(12.0)).line_height(px(16.0)).truncate().child(short.line.clone()));
            div()
                .id(place)
                .role(Role::Button)
                .aria_label(short.title.clone())
                .flex_none()
                .active(|card| card.opacity(0.8))
                .on_click(move |_, window, cx| on_open(&opened, window, cx))
                .child(thumbnail(short, WIDTH, HEIGHT, SIDE, theme).child(words))
        });
        div()
            .id(("shelf", index))
            .w_full()
            .h(px(SHELF))
            .child(
                div()
                    .h(px(HEADING))
                    .px(px(SIDE))
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_size(px(18.0))
                    .font_weight(FontWeight::BOLD)
                    .child(Icon::ShortsFilled.view(24.0, rgb(BRAND)))
                    .child(self.title.clone()),
            )
            .child(
                div()
                    .id("shorts")
                    .w_full()
                    .h(px(HEIGHT))
                    .flex()
                    .gap(px(GAP))
                    .px(px(SIDE))
                    .overflow_x_scroll()
                    .restrict_scroll_to_axis()
                    .track_scroll(&self.scroll)
                    .children(shorts.collect::<Vec<_>>()),
            )
    }
}
