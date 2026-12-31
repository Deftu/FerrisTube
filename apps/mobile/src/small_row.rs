use std::rc::Rc;

use ferristube_ui::icons::Icon;
use ferristube_ui::theme::Theme;
use gpui::prelude::*;
use gpui::{App, Div, FontWeight, Role, SharedString, Stateful, Window, div, px, relative};

use crate::press::Touchable;
use crate::video::Video;
use crate::video_row::{ASPECT, thumbnail};

const PICTURE: f32 = 160.0;
const SIDE: f32 = 12.0;
const ABOVE: f32 = 6.0;
const MORE: f32 = 40.0;
const RADIUS: f32 = 8.0;
pub const ROW: f32 = PICTURE / ASPECT + 2.0 * ABOVE;

// The picture and its words beside each other, as in a playlist.
pub fn small_row(
    index: usize,
    video: &Rc<Video>,
    theme: &Theme,
    on_open: impl Fn(&Rc<Video>, &mut Window, &mut App) + 'static,
    on_more: Option<impl Fn(&Rc<Video>, &mut Window, &mut App) + 'static>,
    cx: &App,
) -> Stateful<Div> {
    let (opened, asked, held) = (video.clone(), video.clone(), video.clone());
    let on_more = on_more.map(Rc::new);
    let on_hold = on_more.clone();
    let has_menu = on_more.is_some();
    let (title, picture) = video.look(cx);
    let more = on_more.map(|on_more| {
        div()
            .id("more")
            .role(Role::Button)
            .aria_label("More")
            .flex_none()
            .size(px(MORE))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .lights_up(theme)
            .on_click(move |_, window, cx| {
                cx.stop_propagation();
                on_more(&asked, window, cx);
            })
            .child(Icon::MoreHorizontal.view(20.0, theme.text))
    });
    div()
        .id(("video", index))
        .role(Role::Button)
        .aria_label(title.clone())
        .w_full()
        .h(px(ROW))
        .pl(px(SIDE))
        .py(px(ABOVE))
        .flex()
        .gap(px(SIDE))
        .ripples(theme)
        .on_click(move |_, window, cx| on_open(&opened, window, cx))
        .when_some(on_hold, |row, on_hold| row.holds(move |window, cx| on_hold(&held, window, cx)))
        .child(
            thumbnail(video, picture, PICTURE, PICTURE / ASPECT, RADIUS, theme)
                .when(video.is_unavailable, |picture| picture.opacity(0.5)),
        )
        .child(
            words(title, video, theme)
                .flex_1()
                .when(!has_menu, |words| words.pr(px(SIDE)))
                .when(video.is_unavailable, |words| words.opacity(0.5)),
        )
        .children(more)
}

// The same on a shelf, with the words below the picture.
pub fn small_card(
    index: usize,
    video: &Rc<Video>,
    theme: &Theme,
    on_open: impl Fn(&Rc<Video>, &mut Window, &mut App) + 'static,
    cx: &App,
) -> Stateful<Div> {
    let opened = video.clone();
    let (title, picture) = video.look(cx);
    div()
        .id(index)
        .role(Role::Button)
        .aria_label(title.clone())
        .flex_none()
        .w(px(PICTURE))
        .ripples(theme)
        .on_click(move |_, window, cx| on_open(&opened, window, cx))
        .child(thumbnail(video, picture, PICTURE, PICTURE / ASPECT, RADIUS, theme))
        .child(words(title, video, theme).pt_2())
}

fn words(title_text: SharedString, video: &Video, theme: &Theme) -> Div {
    let title = div().text_size(px(14.0)).line_height(px(20.0)).font_weight(FontWeight::MEDIUM);
    let line = div().mt(px(2.0)).text_size(px(12.0)).line_height(px(16.0)).text_color(theme.text_secondary);
    div()
        .min_w_0()
        .child(title.line_clamp(2).text_ellipsis().child(title_text))
        .child(line.line_clamp(2).text_ellipsis().child(video.line.clone()))
}

pub fn waiting_small_row(theme: &Theme) -> impl IntoElement + use<> {
    let bar = |share: f32| div().h(px(14.0)).w(relative(share)).rounded(px(4.0)).bg(theme.chip);
    let picture = div().flex_none().w(px(PICTURE)).h_full().rounded(px(RADIUS)).bg(theme.chip);
    let words = div().flex_1().flex().flex_col().gap_2().child(bar(0.9)).child(bar(0.6));
    div().w_full().h(px(ROW)).px(px(SIDE)).py(px(ABOVE)).flex().gap(px(SIDE)).child(picture).child(words)
}
