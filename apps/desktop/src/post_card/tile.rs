use std::rc::Rc;

use ferristube_tidy::Part;
use gpui::prelude::*;
use gpui::{Context, Div, ElementId, EventEmitter, ObjectFit, Stateful, div, img, px};

use super::body::{attached_picture, render_author};
use super::buttons::render_buttons;
use super::pictures::Pictures;
use super::{PADDING, PostCard, RADIUS};
use crate::card_margin::Margin;
use crate::cards::{CardView, avatar, card_frame};
use crate::extensions::hides;
use crate::icons::Icon;
use crate::navigation::PageEvent;
use crate::streamer::without_handles;
use crate::theme::Theme;

// On a shelf that doesn't grow with the window.
pub const TILE_WIDTH: f32 = 352.0;
pub const TILE_HEIGHT: f32 = 218.0;
const LINE: f32 = 20.0;
const BODY: f32 = 100.0;
const AVATAR: f32 = 24.0;

// A post among other cards: the start of it, always as tall, and a click opens the rest.
pub fn post_tile<T: EventEmitter<PageEvent>>(
    id: impl Into<ElementId>,
    post: &Rc<PostCard>,
    width: f32,
    margin: Margin,
    theme: &Theme,
    cx: &Context<T>,
) -> Stateful<Div> {
    let has_avatar = !hides(Part::ChannelPictures, cx);
    let picture = post.pictures.as_ref().and_then(Pictures::first).map(|picture| {
        div()
            .size(px(BODY))
            .flex_none()
            .rounded(px(8.0))
            .bg(theme.chip)
            .child(img(picture.clone()).size_full().aspect_square().rounded(px(8.0)).object_fit(ObjectFit::Cover))
    });
    let picture = picture.or_else(|| {
        let picture = attached_picture(post.attached.as_ref()?, BODY * 1.4, theme, cx)?;
        Some(div().flex_none().child(picture))
    });
    let poll = post.poll.as_ref().map(|poll| poll.summary(cx));
    let lines = if poll.is_some() { 4.0 } else { 5.0 };
    let text = div()
        .flex_1()
        .min_w_0()
        // Line breaks in the text get past the clamp.
        .child(div().max_h(px(lines * LINE)).overflow_hidden().child(without_handles(&post.plain, cx)))
        .children(poll.map(|poll| div().truncate().text_color(theme.text_secondary).child(poll)));
    let head = div()
        .flex()
        .items_center()
        .gap_2()
        .h(px(AVATAR))
        .when(has_avatar, |head| head.child(avatar(post.author_picture(cx), AVATAR, theme)))
        .child(render_author(post, theme, cx).flex_1().min_w_0())
        .children(post.audience.as_ref().map(|_| Icon::Memberships.view(16.0, theme.text_secondary)));
    card_frame(id, &CardView::Post(post.clone()).subject(), Margin::even(margin.around), theme, cx)
        .w(px(width))
        .h(px(TILE_HEIGHT))
        .flex_none()
        .flex()
        .flex_col()
        .p(px(PADDING))
        .border_1()
        .border_color(theme.outline)
        .rounded(px(RADIUS))
        .text_size(px(14.0))
        .line_height(px(LINE))
        .text_color(theme.text)
        .child(head)
        .child(div().h(px(BODY)).mt_3().flex().gap_3().overflow_hidden().child(text).children(picture))
        .child(render_buttons(post, theme, cx))
}
