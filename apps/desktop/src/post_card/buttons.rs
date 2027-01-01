use std::rc::Rc;

use ferristube_backend::{Word, word};
use ferristube_innertube::LikeStatus;
use gpui::prelude::*;
use gpui::{AnyElement, ClickEvent, Context, Div, EventEmitter, FontWeight, SharedString, Stateful, div, px};

use super::{PostCard, PostDeed};
use crate::cards::hides_counts;
use crate::context_menu::Action;
use crate::form::focusable;
use crate::icons::Icon;
use crate::navigation::PageEvent;
use crate::theme::Theme;
use crate::tooltip::tooltip;

pub const ROUND: f32 = 32.0;

fn round_button(
    id: &'static str,
    size: f32,
    icon: AnyElement,
    label: impl Into<SharedString>,
    theme: &Theme,
) -> Stateful<Div> {
    let label = label.into();
    let (hover, pressed) = (theme.chip_hover, theme.text.opacity(0.3));
    focusable(id, theme)
        .size(px(size))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .hover(move |style| style.bg(hover))
        .active(move |style| style.bg(pressed))
        .aria_label(label.clone())
        .tooltip(tooltip(label))
        .child(icon)
}

pub fn render_buttons<T: EventEmitter<PageEvent>>(post: &Rc<PostCard>, theme: &Theme, cx: &Context<T>) -> Div {
    let rating = post.rating.get();
    let rate = |status| {
        let post = post.clone();
        cx.listener(move |_: &mut T, _: &ClickEvent, _, cx| {
            cx.stop_propagation();
            cx.emit(PageEvent::Act(Action::Post(post.clone(), PostDeed::Rate(status))));
        })
    };
    let (like, like_label) = match rating {
        LikeStatus::Liked => (Icon::Liked, Word::Unlike),
        _ => (Icon::Like, Word::LikeComment),
    };
    let (dislike, dislike_label) = match rating {
        LikeStatus::Disliked => (Icon::Disliked, Word::RemoveDislike),
        _ => (Icon::Dislike, Word::DislikeComment),
    };
    let like = post.pop.borrow().view(like.view(24.0, theme.text), "pop");
    let dislike = dislike.view(24.0, theme.text).into_any_element();
    let has_counts = !hides_counts(cx);
    let (shared, opened) = (post.clone(), post.clone());
    let hover = theme.chip_hover;
    let comments = focusable("comments", theme)
        .h(px(ROUND))
        .px(px(10.0))
        .flex()
        .items_center()
        .gap_1()
        .rounded_full()
        .font_weight(FontWeight::MEDIUM)
        .hover(move |style| style.bg(hover))
        .aria_label(word(Word::Comments, cx))
        .tooltip(tooltip(word(Word::Comments, cx)))
        .child(Icon::Comment.view(18.0, theme.text))
        .children(post.comments.clone().filter(|_| has_counts))
        .on_click(cx.listener(move |_, _, _, cx| {
            cx.stop_propagation();
            cx.emit(PageEvent::Go(opened.place()));
        }));
    div()
        .h(px(40.0))
        .mt_1()
        .ml(px(-8.0))
        .flex()
        .items_center()
        .text_size(px(12.0))
        .line_height(px(18.0))
        .child(round_button("like", ROUND, like, word(like_label, cx), theme).on_click(rate(LikeStatus::Liked)))
        .children(post.likes.clone().filter(|_| has_counts))
        .child(
            round_button("dislike", ROUND, dislike, word(dislike_label, cx), theme)
                .ml_2()
                .on_click(rate(LikeStatus::Disliked)),
        )
        .child(
            round_button(
                "share",
                40.0,
                Icon::Share.view(24.0, theme.text).into_any_element(),
                word(Word::Share, cx),
                theme,
            )
            .ml_4()
            .on_click(cx.listener(move |_, _, _, cx| {
                cx.stop_propagation();
                cx.emit(PageEvent::Act(Action::Share(shared.shared())));
            })),
        )
        .child(comments.ml_4())
}

pub fn more_button<T: EventEmitter<PageEvent>>(post: &Rc<PostCard>, theme: &Theme, cx: &Context<T>) -> Stateful<Div> {
    let post = post.clone();
    round_button("post-more", ROUND, Icon::More.view(24.0, theme.text).into_any_element(), "More", theme)
        .absolute()
        .top_2()
        .right_2()
        .on_click(cx.listener(move |_, event: &ClickEvent, _, cx| {
            cx.stop_propagation();
            cx.emit(PageEvent::Menu(post.menu(event.position())));
        }))
}
