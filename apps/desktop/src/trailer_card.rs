use ferristube_backend::{Word, word};
use gpui::prelude::*;
use gpui::{
    AnyElement, Context, Div, Entity, EventEmitter, FontWeight, MouseButton, MouseDownEvent, div, is_right_to_left, px,
};

use crate::card_hover::TrailerPlayer;
use crate::card_margin::Margin;
use crate::cards::{GROUP, VIDEO_ASPECT, VideoCard, card_frame, more_button};
use crate::form::{focusable, reachable_text};
use crate::navigation::PageEvent;
use crate::rich_text::{page_links, rich_text};
use crate::theme::Theme;

const PICTURE: f32 = 424.0;
const TEXT: f32 = 400.0;
const GAP: f32 = 24.0;
// For the menu beside the title.
const MORE: f32 = 32.0;
const LINE: f32 = 20.0;
const LINES: f32 = 7.0;

// The video at the top of a channel's page, with what it is about beside it.
pub fn trailer_card<T: EventEmitter<PageEvent>>(
    video: &VideoCard,
    player: &Entity<TrailerPlayer>,
    width: f32,
    theme: &Theme,
    cx: &Context<T>,
) -> Div {
    let is_narrow = width < PICTURE + GAP + TEXT * 0.6;
    let picture_width = if is_narrow { width } else { PICTURE.min(width * 0.5) };
    let subject = video.subject(None);
    let (name, image) = video.look(cx);
    let picture = video.thumbnail.view_of(image, picture_width, picture_width / VIDEO_ASPECT, theme);
    let picture: AnyElement = if player.read(cx).is_unfit() {
        card_frame("trailer", &subject, Margin::NEAR, theme, cx)
            .flex_none()
            .w(px(picture_width))
            .child(picture)
            .into_any_element()
    } else {
        let asked = subject.clone();
        // Not inside the picture, which would cut the ring of the focus off.
        let playing = div().relative().flex_none().w(px(picture_width)).child(picture).child(player.clone());
        let menu = cx.listener(move |_, event: &MouseDownEvent, _, cx| {
            cx.stop_propagation();
            cx.emit(PageEvent::Menu(asked.menu(event.position, cx)));
        });
        playing.on_mouse_down(MouseButton::Right, menu).into_any_element()
    };
    let is_title_rtl = is_right_to_left(&name);
    let (opened, again) = (subject.clone(), subject.clone());
    let title = reachable_text(div().id("trailer-title"), theme.text)
        .min_w_0()
        .cursor_pointer()
        .font_weight(FontWeight::MEDIUM)
        .line_clamp(2)
        .text_ellipsis()
        .child(name)
        .on_click(cx.listener(move |_, _, _, cx| cx.emit(PageEvent::Go(opened.place()))));
    let (on_open, on_menu) = page_links(cx);
    let is_about_rtl = video.about.as_ref().is_some_and(|about| is_right_to_left(&about.text));
    let about = video.about.as_ref().filter(|about| !about.text.is_empty()).map(|about| {
        let about = rich_text("trailer-text".into(), about, on_open);
        div().pt_4().pr(px(MORE)).child(about.on_menu(on_menu).shortened(px(LINES * LINE), theme.page())).child(
            div().flex().when(is_about_rtl, Styled::justify_end).child(
                focusable("trailer-more", theme)
                    .ml(px(-2.0))
                    .rounded(px(4.0))
                    .text_size(px(12.0))
                    .line_height(px(18.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme.text_secondary)
                    .child(word(Word::TrailerMore, cx))
                    .on_click(cx.listener(move |_, _, _, cx| cx.emit(PageEvent::Go(again.place())))),
            ),
        )
    });
    let text = div()
        .min_w_0()
        .when(!is_narrow, |text| text.flex_1().max_w(px(TEXT + MORE)))
        .text_size(px(14.0))
        .line_height(px(LINE))
        .relative()
        .child(div().pr(px(MORE)).child(title))
        .child(more_button(&subject, theme, cx).absolute().top(px(-10.0)).right(px(-10.0)))
        .child(
            div()
                .pt_4()
                .pr(px(MORE))
                .flex()
                .when(is_title_rtl, Styled::justify_end)
                .text_size(px(12.0))
                .line_height(px(18.0))
                .text_color(theme.text_secondary)
                .children(video.details_line(theme, cx)),
        )
        .children(about);
    let row = div().group(GROUP).w(px(width)).flex().items_start().child(picture).child(text);
    if is_narrow { row.flex_col().items_stretch().gap_3() } else { row.gap(px(GAP)) }
}
