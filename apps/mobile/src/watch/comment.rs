use std::rc::Rc;

use ferristube_backend::{Translation, reply_label};
use ferristube_innertube::{Comment as Found, CommentActions, LikeStatus, Replies, RichText};
use ferristube_ui::icons::Icon;
use ferristube_ui::rich_text::{OnOpen, rich_text};
use ferristube_ui::theme::{BRAND, Theme};
use gpui::prelude::*;
use gpui::{App, ClickEvent, Div, FontWeight, ImageSource, Role, SharedString, Stateful, Window, div, px, rgb};

use crate::video_row::avatar;

const SIDE: f32 = 16.0;
const LINE: f32 = 20.0;
// Longer texts are cut.
const CLOSED: f32 = 4.0 * LINE;
const AVATAR: f32 = 32.0;
const REPLY_AVATAR: f32 = 24.0;
const BUTTON: f32 = 40.0;
const DOT: &str = " · ";

// One comment, ready to be drawn.
pub struct Comment {
    author: SharedString,
    // The author and the age.
    line: SharedString,
    is_uploader: bool,
    pub avatar: Option<ImageSource>,
    pub channel: Option<String>,
    pinned: Option<SharedString>,
    is_loved: bool,
    content: RichText,
    pub translation: Option<Translation>,
    likes: Option<SharedString>,
    likes_with_yours: Option<SharedString>,
    pub rating: LikeStatus,
    pub actions: CommentActions,
    // The vote that's on its way.
    pub vote: Option<Rc<()>>,
    pub is_open: bool,
    replies_label: Option<SharedString>,
    pub replies: Option<Replies>,
    // 0 for a comment, more for a reply.
    pub level: usize,
}

#[derive(Clone, Copy, Debug)]
pub enum Press {
    Text,
    Author,
    Translate,
    Rate(LikeStatus),
    Replies,
}

impl Comment {
    pub fn new(found: Found, level: usize) -> Self {
        let line = [Some(found.author.as_str()), found.published.as_deref()];
        let has_replies = level == 0 && (found.reply_count > 0 || found.replies.is_some());
        Self {
            line: line.into_iter().flatten().collect::<Vec<_>>().join(DOT).into(),
            author: found.author.into(),
            is_uploader: found.is_uploader,
            avatar: found.avatar.map(Into::into),
            channel: found.channel_id,
            pinned: found.pinned.map(Into::into),
            is_loved: found.heart.is_some(),
            content: found.content,
            translation: found.translate.map(Into::into),
            likes: found.likes.map(Into::into),
            likes_with_yours: found.likes_with_yours.map(Into::into),
            rating: found.rating,
            actions: found.actions,
            vote: None,
            is_open: false,
            replies_label: has_replies.then(|| reply_label(found.reply_count)),
            replies: found.replies,
            level,
        }
    }

    fn likes(&self) -> Option<SharedString> {
        let with_yours = self.likes_with_yours.clone().filter(|_| self.rating == LikeStatus::Liked);
        with_yours.or_else(|| self.likes.clone())
    }

    fn shown(&self) -> &RichText {
        self.translation.as_ref().and_then(Translation::shown).unwrap_or(&self.content)
    }

    pub fn text(&self) -> SharedString {
        self.content.text.clone().into()
    }

    pub fn view(
        &self,
        index: usize,
        // Already open below, so there's no way to them.
        has_replies_below: bool,
        theme: &Theme,
        on_open: OnOpen,
        on_press: impl Fn(Press, &mut Window, &mut App) + Clone + 'static,
    ) -> Div {
        let press = |what: Press| {
            let on_press = on_press.clone();
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| on_press(what, window, cx)
        };
        let like = if self.rating == LikeStatus::Liked { Icon::Liked } else { Icon::Like };
        let dislike = if self.rating == LikeStatus::Disliked { Icon::Disliked } else { Icon::Dislike };
        let end = div()
            .bg(theme.background)
            .pl_1()
            .flex()
            .child("… ")
            .child(div().text_color(theme.text_secondary).font_weight(FontWeight::MEDIUM).child("Read more"));
        let text = rich_text(("comment-text", index).into(), self.shown(), on_open);
        let text = if self.is_open { text } else { text.shortened_with(px(CLOSED), end) };
        let author = div()
            .min_w_0()
            .truncate()
            .text_size(px(12.0))
            .line_height(px(16.0))
            .text_color(theme.text_secondary)
            .child(self.line.clone());
        let author =
            author.when(self.is_uploader, |line| line.px(px(6.0)).rounded_full().bg(theme.chip).text_color(theme.text));
        let label = |label: SharedString| {
            div()
                .text_size(px(13.0))
                .line_height(px(LINE))
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.link)
                .child(label)
        };
        let is_reply = self.level > 0;
        let size = if is_reply { REPLY_AVATAR } else { AVATAR };
        div()
            .w_full()
            .pl(px(SIDE + if is_reply { AVATAR + 12.0 } else { 0.0 }))
            .pr(px(SIDE))
            .pt_3()
            .flex()
            .gap_3()
            .child(
                avatar(self.avatar.clone(), size, theme)
                    .id(("author", index))
                    .role(Role::Button)
                    .aria_label(self.author.clone())
                    .on_click(press(Press::Author)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .items_start()
                    .children(self.pinned.clone().map(|text| {
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .pb_1()
                            .text_size(px(12.0))
                            .text_color(theme.text_secondary)
                            .child(Icon::Pin.view(14.0, theme.text_secondary))
                            .child(text)
                    }))
                    .child(author)
                    .child(
                        div()
                            .id(("comment", index))
                            .w_full()
                            .pt(px(2.0))
                            .text_size(px(14.0))
                            .line_height(px(LINE))
                            .on_click(press(Press::Text))
                            .child(text),
                    )
                    .children(self.translation.as_ref().map(|translation| {
                        label(translation.label())
                            .id(("translate", index))
                            .role(Role::Button)
                            .py_1()
                            .on_click(press(Press::Translate))
                    }))
                    .child(
                        div()
                            .ml(px(-10.0))
                            .flex()
                            .items_center()
                            .text_size(px(12.0))
                            .text_color(theme.text_secondary)
                            .child(
                                button(("like-comment", index), like, "Like", theme)
                                    .on_click(press(Press::Rate(LikeStatus::Liked))),
                            )
                            .children(self.likes())
                            .child(
                                button(("dislike-comment", index), dislike, "Dislike", theme)
                                    .ml_2()
                                    .on_click(press(Press::Rate(LikeStatus::Disliked))),
                            )
                            .when(self.is_loved, |row| row.child(Icon::Heart.view(14.0, rgb(BRAND)))),
                    )
                    .children(self.replies_label.clone().filter(|_| !has_replies_below).map(|text| {
                        label(text)
                            .id(("replies", index))
                            .role(Role::Button)
                            .aria_label(SharedString::from(format!("Replies to {}", self.author)))
                            .h(px(BUTTON))
                            .flex()
                            .items_center()
                            .on_click(press(Press::Replies))
                    })),
            )
    }
}

fn button(id: (&'static str, usize), icon: Icon, label: &'static str, theme: &Theme) -> Stateful<Div> {
    let pressed = theme.chip;
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .flex_none()
        .size(px(BUTTON))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .active(move |button| button.bg(pressed))
        .child(icon.view(18.0, theme.text))
}
