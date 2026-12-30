use std::rc::Rc;

use ferristube_ui::icons::Icon;
use ferristube_ui::theme::{BRAND, Theme, black, white};
use gpui::prelude::*;
use gpui::{
    App, ClickEvent, Div, FontWeight, ImageSource, ObjectFit, Role, Stateful, Window, div, img, px, relative, rgb,
};

use crate::video::Video;

pub const ASPECT: f32 = 16.0 / 9.0;
const SIDE: f32 = 12.0;
const AVATAR: f32 = 36.0;
const MORE: f32 = 40.0;
const TEXT: f32 = 62.0;
const ABOVE_TEXT: f32 = 12.0;
const BELOW: f32 = 16.0;
const PROGRESS: f32 = 3.0;

pub fn row_height(width: f32) -> f32 {
    width / ASPECT + ABOVE_TEXT + TEXT + BELOW
}

// Across the whole page, as in Home.
pub fn video_row(
    index: usize,
    video: &Rc<Video>,
    width: f32,
    on_open: impl Fn(&Rc<Video>, &mut Window, &mut App) + 'static,
    on_more: impl Fn(&Rc<Video>, &mut Window, &mut App) + 'static,
    on_channel: Option<impl Fn(&ClickEvent, &mut Window, &mut App) + 'static>,
    cx: &App,
) -> Stateful<Div> {
    let (opened, asked) = (video.clone(), video.clone());
    let theme = cx.global::<Theme>();
    let pressed = theme.chip;
    let (title, picture) = video.look(cx);
    div()
        .id(("video", index))
        .w_full()
        .h(px(row_height(width)))
        .role(Role::Button)
        .aria_label(title.clone())
        .active(move |row| row.bg(pressed))
        .on_click(move |_, window, cx| on_open(&opened, window, cx))
        .child(thumbnail(video, picture, width, width / ASPECT, 0.0, theme))
        .child(
            div()
                .pt(px(ABOVE_TEXT))
                .pl(px(SIDE))
                .flex()
                .items_start()
                .gap(px(SIDE))
                .child(match on_channel {
                    Some(on_channel) => avatar(video.avatar.clone(), AVATAR, theme)
                        .id("channel")
                        .role(Role::Button)
                        .aria_label(video.channel.clone().unwrap_or_else(|| "Channel".into()))
                        .on_click(move |event, window, cx| {
                            cx.stop_propagation();
                            on_channel(event, window, cx);
                        })
                        .into_any_element(),
                    None => avatar(video.avatar.clone(), AVATAR, theme).into_any_element(),
                })
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .h(px(TEXT))
                        .child(
                            div()
                                .text_size(px(15.0))
                                .line_height(px(20.0))
                                .font_weight(FontWeight::MEDIUM)
                                .line_clamp(2)
                                .text_ellipsis()
                                .child(title),
                        )
                        .child(
                            div()
                                .mt(px(4.0))
                                .text_size(px(12.0))
                                .line_height(px(16.0))
                                .text_color(theme.text_secondary)
                                .truncate()
                                .child(video.line.clone()),
                        ),
                )
                .child(
                    div()
                        .id("more")
                        .role(Role::Button)
                        .aria_label("More")
                        .flex_none()
                        .size(px(MORE))
                        .mt(px(-8.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .active(move |button| button.bg(pressed))
                        .on_click(move |_, window, cx| {
                            cx.stop_propagation();
                            on_more(&asked, window, cx);
                        })
                        .child(Icon::More.view(20.0, theme.text)),
                ),
        )
}

pub fn thumbnail(
    video: &Video,
    picture: Option<ImageSource>,
    width: f32,
    height: f32,
    radius: f32,
    theme: &Theme,
) -> Div {
    let badge = video.badge.clone().map(|text| {
        div()
            .absolute()
            .right(px(8.0))
            .bottom(px(8.0))
            .flex()
            .items_center()
            .gap_1()
            .px_1()
            .py(px(1.0))
            .rounded(px(4.0))
            .bg(if video.is_live { rgb(BRAND).into() } else { black(0.6) })
            .text_color(white(1.0))
            .text_size(px(12.0))
            .line_height(px(18.0))
            .font_weight(FontWeight::MEDIUM)
            .children(video.badge_icon.map(|icon| icon.view(12.0, white(1.0))))
            .child(text)
    });
    let progress = video.progress.filter(|progress| *progress > 0.0).map(|progress| {
        div()
            .absolute()
            .left_0()
            .bottom_0()
            .w_full()
            .h(px(PROGRESS))
            .bg(white(0.4))
            .child(div().h_full().w(relative(progress.min(1.0))).bg(rgb(BRAND)))
    });
    div()
        .relative()
        .flex_none()
        .w(px(width))
        .h(px(height))
        .overflow_hidden()
        .rounded(px(radius))
        .bg(theme.chip)
        .children(picture.map(|picture| {
            // Without a ratio, GPUI lays the picture out in its own, past the frame.
            img(picture).size_full().aspect_ratio(width / height).rounded(px(radius)).object_fit(ObjectFit::Cover)
        }))
        .children(badge)
        .children(progress)
}

pub fn avatar(picture: Option<ImageSource>, size: f32, theme: &Theme) -> Div {
    div()
        .flex_none()
        .size(px(size))
        .rounded_full()
        .bg(theme.chip)
        .children(picture.map(|picture| img(picture).size_full().rounded_full().object_fit(ObjectFit::Cover)))
}

// Where the videos will be, while they load.
pub fn waiting_row(width: f32, theme: &Theme) -> impl IntoElement + use<> {
    let bar = |share: f32| div().h(px(14.0)).w(relative(share)).rounded(px(4.0)).bg(theme.chip);
    div()
        .flex_none()
        .w_full()
        .h(px(row_height(width)))
        .child(div().w_full().h(px(width / ASPECT)).bg(theme.chip))
        .child(
            div()
                .pt(px(ABOVE_TEXT))
                .px(px(SIDE))
                .flex()
                .gap(px(SIDE))
                .child(avatar(None, AVATAR, theme))
                .child(div().flex_1().pt(px(3.0)).flex().flex_col().gap(px(8.0)).child(bar(0.9)).child(bar(0.55))),
        )
}
