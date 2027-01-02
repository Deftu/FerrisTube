use std::rc::Rc;

use ferristube_backend::{Word, word_or};
use ferristube_text as text;
use ferristube_ui::icons::Icon;
use ferristube_ui::theme::Theme;
use gpui::prelude::*;
use gpui::{App, Div, FontWeight, Role, SharedString, Stateful, Window, div, px, relative};

use crate::letters::{are_large, are_usual, beside};
use crate::press::Touchable;
use crate::video::Video;
use crate::video_row::{ASPECT, thumbnail};

const PICTURE: f32 = 160.0;
const SIDE: f32 = 12.0;
const ABOVE: f32 = 6.0;
const MORE: f32 = 40.0;
const RADIUS: f32 = 8.0;
// The letters of the title and of the line below it, and how high their lines are.
const TITLE: (f32, f32) = (14.0, 20.0);
const LINE: (f32, f32) = (12.0, 16.0);
const BETWEEN: f32 = 2.0;
// With large letters, so that there's more room for the words.
const NARROW_PICTURE: f32 = 120.0;
const ROW: f32 = PICTURE / ASPECT + 2.0 * ABOVE;

// All of them are as high, whatever is in them.
pub fn small_row_height() -> f32 {
    if are_usual() { ROW } else { ROW.max(words_height() + 2.0 * ABOVE) }
}

// For a narrow list beside a video, where the words need the room more than the picture.
pub fn narrow_row_height() -> f32 {
    words_height().max(NARROW_PICTURE / ASPECT) + 2.0 * ABOVE
}

fn words_height() -> f32 {
    [TITLE, TITLE, LINE, LINE].map(|(letters, line)| beside(letters, line)).iter().sum::<f32>() + BETWEEN
}

// The picture and its words beside each other, as in a playlist.
pub fn small_row(
    index: usize,
    video: &Rc<Video>,
    theme: &Theme,
    on_open: impl Fn(&Rc<Video>, &mut Window, &mut App) + 'static,
    on_more: Option<impl Fn(&Rc<Video>, &mut Window, &mut App) + 'static>,
    cx: &App,
) -> Stateful<Div> {
    let picture = if are_large() { NARROW_PICTURE } else { PICTURE };
    row(index, video, (picture, small_row_height()), theme, on_open, on_more, cx)
}

pub fn narrow_row(
    index: usize,
    video: &Rc<Video>,
    theme: &Theme,
    on_open: impl Fn(&Rc<Video>, &mut Window, &mut App) + 'static,
    on_more: Option<impl Fn(&Rc<Video>, &mut Window, &mut App) + 'static>,
    cx: &App,
) -> Stateful<Div> {
    row(index, video, (NARROW_PICTURE, narrow_row_height()), theme, on_open, on_more, cx)
}

fn row(
    index: usize,
    video: &Rc<Video>,
    // Of the picture and of the row.
    (width, height): (f32, f32),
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
            .aria_label(word_or(Word::MoreActions, text::common::MORE.get(), cx))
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
        .h(px(height))
        .pl(px(SIDE))
        .py(px(ABOVE))
        .flex()
        .gap(px(SIDE))
        .ripples(theme)
        .on_click(move |_, window, cx| on_open(&opened, window, cx))
        .when_some(on_hold, |row, on_hold| row.holds(move |window, cx| on_hold(&held, window, cx)))
        .child(
            thumbnail(video, picture, width, width / ASPECT, RADIUS, theme)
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
    let title = div().text_size(px(TITLE.0)).line_height(px(TITLE.1)).font_weight(FontWeight::MEDIUM);
    let line = div().mt(px(BETWEEN)).text_size(px(LINE.0)).line_height(px(LINE.1)).text_color(theme.text_secondary);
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
