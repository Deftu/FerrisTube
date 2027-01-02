use std::rc::Rc;

use ferristube_backend::{Word, word_or};
use ferristube_text as text;
use ferristube_ui::icons::Icon;
use ferristube_ui::theme::{BRAND, Theme, black, white};
use gpui::prelude::*;
use gpui::{
    App, ClickEvent, Corners, Div, FontWeight, ImageSource, Img, ObjectFit, Pixels, Role, Stateful, Window, div, img,
    px, relative, rgb,
};

use crate::letters::are_large;
use crate::motion::PICTURE;
use crate::press::Touchable;
use crate::video::Video;

pub const ASPECT: f32 = 16.0 / 9.0;
const SIDE: f32 = 12.0;
const AVATAR: f32 = 36.0;
const TITLE_LINE: f32 = 20.0;
// The middle of the dots is this far from the right edge.
const MORE: f32 = 48.0;
const MORE_SIDE: f32 = 4.0;
const ABOVE_TEXT: f32 = 12.0;
const BELOW: f32 = 24.0;
const BETWEEN_FACTS: f32 = 8.0;
// Of a line that begins with the name of a channel, which would be gone otherwise.
const MOST_FACTS: f32 = 0.75;
const VIEWS: f32 = 12.0;
const PROGRESS: f32 = 3.0;

// The picture above its words. `radius` is how round its corners are.
pub fn video_row(
    index: usize,
    video: &Rc<Video>,
    (width, radius): (f32, f32),
    on_open: impl Fn(&Rc<Video>, &mut Window, &mut App) + 'static,
    on_more: impl Fn(&Rc<Video>, &mut Window, &mut App) + 'static,
    on_channel: Option<impl Fn(&ClickEvent, &mut Window, &mut App) + 'static>,
    cx: &App,
) -> Stateful<Div> {
    let (opened, asked, held) = (video.clone(), video.clone(), video.clone());
    let on_more = Rc::new(on_more);
    let on_hold = on_more.clone();
    let theme = cx.global::<Theme>();
    let (title, picture) = video.look(cx);
    let most = if video.channel.is_some() { MOST_FACTS } else { 1.0 };
    div()
        .id(("video", index))
        .w_full()
        .pb(px(BELOW))
        .role(Role::Button)
        .aria_label(title.clone())
        .ripples(theme)
        .on_click(move |_, window, cx| on_open(&opened, window, cx))
        .holds(move |window, cx| on_hold(&held, window, cx))
        .child(thumbnail(video, picture, width, width / ASPECT, radius, theme))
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
                        .aria_label(video.channel.clone().unwrap_or_else(|| text::channel::UNNAMED.get().into()))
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
                        .child(
                            div()
                                .text_size(px(16.0))
                                .line_height(px(TITLE_LINE))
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
                                .flex()
                                .map(|line| if are_large() { line.flex_col() } else { line.gap(px(BETWEEN_FACTS)) })
                                .children(video.channel.clone().map(|name| div().min_w_0().truncate().child(name)))
                                .child(facts(video, theme).map(|facts| {
                                    if are_large() { facts.min_w_0() } else { facts.flex_none().max_w(relative(most)) }
                                })),
                        ),
                )
                .child(
                    div()
                        .id("more")
                        .role(Role::Button)
                        .aria_label(word_or(Word::MoreActions, text::common::MORE.get(), cx))
                        .flex_none()
                        .size(px(MORE))
                        .mt(px((TITLE_LINE - MORE) / 2.0))
                        .mr(px(MORE_SIDE))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .lights_up(theme)
                        .on_click(move |_, window, cx| {
                            cx.stop_propagation();
                            on_more(&asked, window, cx);
                        })
                        .child(Icon::MoreHorizontal.view(22.0, theme.text)),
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
    thumbnail_in(video, picture, (width, height), Corners::all(px(radius)), theme)
}

pub fn thumbnail_in(
    video: &Video,
    picture: Option<ImageSource>,
    (width, height): (f32, f32),
    corners: Corners<Pixels>,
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
            .px(px(6.0))
            .rounded_full()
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
        .rounded_in(corners)
        .bg(theme.chip)
        .children(picture.map(|picture| {
            // Without a ratio, GPUI lays the picture out in its own, past the frame.
            img(picture)
                .id("picture")
                .size_full()
                .aspect_ratio(width / height)
                .rounded_in(corners)
                .object_fit(ObjectFit::Cover)
                .fade_in(PICTURE)
        }))
        .children(badge)
        .children(progress)
}

trait Rounded: Styled {
    fn rounded_in(self, corners: Corners<Pixels>) -> Self {
        let Corners { top_left, top_right, bottom_right, bottom_left } = corners;
        self.rounded_tl(top_left).rounded_tr(top_right).rounded_br(bottom_right).rounded_bl(bottom_left)
    }
}

impl<T: Styled> Rounded for T {}

pub fn avatar(picture: Option<ImageSource>, size: f32, theme: &Theme) -> Div {
    avatar_of(picture.map(img), size, theme)
}

pub fn avatar_of(picture: Option<Img>, size: f32, theme: &Theme) -> Div {
    div().flex_none().size(px(size)).rounded_full().bg(theme.chip).children(
        picture.map(|picture| {
            picture.id("avatar").size_full().rounded_full().object_fit(ObjectFit::Cover).fade_in(PICTURE)
        }),
    )
}

// The views behind a small triangle, and the age.
pub fn facts(video: &Video, theme: &Theme) -> Div {
    let views = video.views.clone().map(|views| {
        let icon = Icon::PlayOutline.view(VIEWS, theme.text_secondary);
        div().flex_none().flex().items_center().gap(px(1.0)).child(icon).child(views)
    });
    let age = video.age.clone().map(|age| div().min_w_0().truncate().child(age));
    // Lists of other things have one line of their own.
    let other = (views.is_none() && age.is_none()).then(|| {
        let other = div().min_w_0().child(video.other_line());
        if are_large() { other.line_clamp(2).text_ellipsis() } else { other.truncate() }
    });
    div().flex().gap(px(BETWEEN_FACTS)).children(views).children(age).children(other)
}

pub fn waiting_bar(share: f32, theme: &Theme) -> Div {
    div().h(px(12.0)).w(relative(share)).rounded(px(4.0)).bg(theme.chip)
}

// Where the videos will be, while they load.
pub fn waiting_row(width: f32, theme: &Theme) -> impl IntoElement + use<> {
    let words = div().flex_1().pt(px(4.0)).flex().flex_col().gap(px(10.0));
    div().flex_none().w_full().pb(px(BELOW)).child(div().w_full().h(px(width / ASPECT)).bg(theme.chip)).child(
        div()
            .pt(px(ABOVE_TEXT))
            .px(px(SIDE))
            .flex()
            .gap(px(SIDE))
            .child(avatar(None, AVATAR, theme))
            .child(words.child(waiting_bar(0.9, theme)).child(waiting_bar(0.55, theme))),
    )
}
