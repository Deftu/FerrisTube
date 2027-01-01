use std::rc::Rc;

use ferristube_backend::{Word, word};
use ferristube_tidy::Part;
use gpui::prelude::*;
use gpui::{
    Context, Div, ElementId, EventEmitter, FontWeight, KeyDownEvent, MouseButton, MouseDownEvent, Stateful, div, px,
};

use super::buttons::{ROUND, more_button, render_buttons};
use super::{PADDING, PostCard, PostDeed, RADIUS};
use crate::card_margin::Margin;
use crate::cards::{CardView, avatar, card_frame, channel_link};
use crate::context_menu::Action;
use crate::extensions::hides;
use crate::form::focusable;
use crate::icons::Icon;
use crate::member_badge::member_badge;
use crate::navigation::PageEvent;
use crate::rich_text::{page_links, rich_text};
use crate::streamer::channel_label;
use crate::theme::Theme;

// As wide as the website's.
pub const POST_WIDTH: f32 = 642.0;
pub const POST_GAP: f32 = 24.0;
const AVATAR: f32 = 40.0;
const TEXT_LEFT: f32 = 56.0;
const LINE: f32 = 22.0;
const FOLDED: f32 = 4.0 * LINE;
const ATTACHED: f32 = 168.0;

// The whole post, as wide as it's told to be. Its height follows from what is in it.
pub fn post_card<T: EventEmitter<PageEvent>>(
    id: impl Into<ElementId>,
    post: &Rc<PostCard>,
    width: f32,
    theme: &Theme,
    cx: &Context<T>,
) -> Stateful<Div> {
    let (asked, opened) = (post.clone(), post.clone());
    let (focus, ring) = (post.state.focus(cx).clone(), theme.text);
    div()
        .id(id)
        .relative()
        .w(px(width))
        .flex_none()
        .p(px(PADDING))
        .pb_2()
        .border_1()
        .border_color(theme.outline)
        .rounded(px(RADIUS))
        .track_focus(&focus)
        .focus_visible(move |style| style.border_color(ring))
        // Its text could not be selected if a click opened it.
        .on_key_down(cx.listener(move |_, event: &KeyDownEvent, window, cx| {
            if event.keystroke.key == "enter" && opened.state.focus(cx).is_focused(window) {
                cx.stop_propagation();
                cx.emit(PageEvent::Go(opened.place()));
            }
        }))
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |_, event: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                cx.emit(PageEvent::Menu(asked.menu(event.position)));
            }),
        )
        .child(render_body(post, width - 2.0 * PADDING - 2.0, false, theme, cx))
        .child(more_button(post, theme, cx))
}

// `is_part` is for one that another post passes on.
fn render_body<T: EventEmitter<PageEvent>>(
    post: &Rc<PostCard>,
    width: f32,
    is_part: bool,
    theme: &Theme,
    cx: &Context<T>,
) -> Div {
    let has_avatar = !hides(Part::ChannelPictures, cx);
    let room = if has_avatar { width - TEXT_LEFT } else { width };
    let picture = has_avatar.then(|| {
        channel_link("avatar", post.channel_id.as_ref(), cx).flex_none().w(px(TEXT_LEFT)).child(avatar(
            post.author_picture(cx),
            AVATAR,
            theme,
        ))
    });
    let audience = post.audience.clone().map(|audience| {
        div()
            .flex()
            .child(div().px_1().rounded(px(4.0)).bg(theme.chip).font_weight(FontWeight::MEDIUM).child(audience))
            .pb_1()
            .text_size(px(12.0))
            .line_height(px(18.0))
    });
    let column = div()
        .w(px(room))
        .flex()
        .flex_col()
        .items_start()
        .children(audience)
        .child(render_author(post, theme, cx).h(px(20.0)).pr(px(ROUND)).mb(px(2.0)))
        .children((!post.text.text.is_empty()).then(|| render_text(post, theme, cx)))
        .children(render_attachment(post, room, theme, cx).map(|part| part.w_full().pt_3()))
        .children(post.shared.as_ref().map(|shared| {
            // It is part of this one, so it has no buttons of its own.
            div()
                .w_full()
                .mt_3()
                .p(px(PADDING))
                .border_1()
                .border_color(theme.outline)
                .rounded(px(RADIUS))
                .child(render_body(shared, room - 2.0 * PADDING - 2.0, true, theme, cx).id("shared"))
        }))
        .children((!is_part).then(|| render_buttons(post, theme, cx)));
    div().flex().children(picture).child(column)
}

pub fn render_author<T: EventEmitter<PageEvent>>(post: &Rc<PostCard>, theme: &Theme, cx: &Context<T>) -> Div {
    let opened = post.clone();
    let hover = theme.text;
    let name = channel_link("author", post.channel_id.as_ref(), cx)
        .flex()
        .min_w_0()
        .items_center()
        .gap_1()
        .cursor_pointer()
        .font_weight(FontWeight::MEDIUM)
        .child(div().truncate().child(post.author_label(cx)))
        .when(post.is_verified, |name| name.child(Icon::Verified.view(12.0, theme.text_secondary)));
    let time = post.published.clone().map(|time| {
        div()
            .id("time")
            .flex_none()
            .ml_1()
            .cursor_pointer()
            .text_color(theme.text_secondary)
            .hover(move |style| style.text_color(hover))
            .child(time)
            .on_click(cx.listener(move |_, _, _, cx| {
                cx.stop_propagation();
                cx.emit(PageEvent::Go(opened.place()));
            }))
    });
    div()
        .max_w_full()
        .flex()
        .gap_1()
        .text_size(px(12.0))
        .line_height(px(18.0))
        .child(name)
        .children(post.member.as_ref().and_then(|badge| member_badge("member", badge, theme, cx)))
        .children(time)
}

fn render_text<T: EventEmitter<PageEvent>>(post: &Rc<PostCard>, theme: &Theme, cx: &Context<T>) -> Div {
    let (on_open, on_menu) = page_links(cx);
    let text = rich_text("text".into(), &post.shown_text(), on_open).on_menu(on_menu);
    let is_unfolded = post.is_unfolded.get();
    let measured = post.clone();
    let text = div()
        .w_full()
        .text_size(px(16.0))
        .line_height(px(LINE))
        .when(!is_unfolded, |text| text.max_h(px(FOLDED)).overflow_hidden())
        // The text is as tall as it wants to be in there.
        .on_children_prepainted(move |bounds, window, _| {
            let is_long = bounds.first().is_some_and(|text| text.size.height > px(FOLDED + 1.0));
            if measured.is_long.replace(is_long) != is_long {
                window.request_animation_frame();
            }
        })
        .child(div().w_full().child(text));
    let folded = post.clone();
    let toggle = post.is_long.get().then(|| {
        focusable("read-more", theme)
            .mt_1()
            .ml(px(-2.0))
            .rounded(px(4.0))
            .text_size(px(14.0))
            .line_height(px(20.0))
            .font_weight(FontWeight::MEDIUM)
            .text_color(theme.text_secondary)
            .hover(|style| style.underline())
            .child(word(if is_unfolded { Word::ReadLess } else { Word::ReadMore }, cx))
            .on_click(cx.listener(move |_, _, _, cx| {
                folded.is_unfolded.set(!is_unfolded);
                cx.notify();
            }))
    });
    let translated = post.clone();
    let translate = post.translation.as_ref().map(|translation| {
        focusable("translate", theme)
            .mt_1()
            .ml(px(-2.0))
            .rounded(px(4.0))
            .text_size(px(14.0))
            .line_height(px(20.0))
            .font_weight(FontWeight::MEDIUM)
            .text_color(theme.text_secondary)
            .hover(|style| style.underline())
            .child(translation.borrow().label(cx))
            .on_click(cx.listener(move |_, _, _, cx| {
                cx.stop_propagation();
                cx.emit(PageEvent::Act(Action::Post(translated.clone(), PostDeed::Translate)));
            }))
    });
    div().w_full().flex().flex_col().items_start().child(text).children(toggle).children(translate)
}

fn render_attachment<T: EventEmitter<PageEvent>>(
    post: &Rc<PostCard>,
    width: f32,
    theme: &Theme,
    cx: &Context<T>,
) -> Option<Div> {
    if let Some(pictures) = &post.pictures {
        return Some(div().children(pictures.view(post, width, theme, cx)));
    }
    if let Some(poll) = &post.poll {
        return Some(poll.view(post, theme, cx));
    }
    let card = post.attached.as_ref()?;
    let subject = card.subject();
    let (name, details, channel, id) = match card {
        CardView::Video(video) => {
            (video.look(cx).0, video.details_line(theme, cx), &video.channel, video.channel_id.as_ref())
        }
        CardView::Playlist(playlist) => (playlist.title.clone(), None, &playlist.channel, playlist.channel_id.as_ref()),
        _ => return None,
    };
    let channel = channel.as_ref().map(|channel| channel_label(channel, id, cx));
    let picture = attached_picture(card, ATTACHED.min(width * 0.45), theme, cx)?;
    let text = div()
        .flex_1()
        .min_w_0()
        .text_size(px(12.0))
        .line_height(px(18.0))
        .text_color(theme.text_secondary)
        .child(
            div()
                .line_clamp(2)
                .text_ellipsis()
                .pb_1()
                .text_size(px(14.0))
                .line_height(px(20.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.text)
                .child(name),
        )
        .children(channel.map(|channel| div().truncate().child(channel)))
        .children(details);
    Some(
        div()
            .child(card_frame("attached", &subject, Margin::NEAR, theme, cx).flex().gap_3().child(picture).child(text)),
    )
}

pub fn attached_picture<T>(card: &CardView, width: f32, theme: &Theme, cx: &Context<T>) -> Option<Div> {
    let height = width * 9.0 / 16.0;
    match card {
        CardView::Video(video) => Some(video.thumbnail.view_of(video.look(cx).1, width, height, theme)),
        CardView::Playlist(playlist) => Some(playlist.stack(width, theme, cx)),
        _ => None,
    }
}
