use std::rc::Rc;

use ferristube_backend::{ReplyCount, Translation, Word, word, word_or};
use ferristube_innertube::{Comment as Found, CommentActions, EditedComment, LikeStatus, Replies, RichText};
use ferristube_ui::icons::Icon;
use ferristube_ui::rich_text::{OnOpen, rich_text};
use ferristube_ui::theme::{BRAND, Theme};
use gpui::prelude::*;
use gpui::{App, ClickEvent, Div, FontWeight, ImageSource, Role, SharedString, Stateful, Window, div, px, rgb};

use crate::letters::{Grows, TEXT, beside};
use crate::press::Touchable;
use crate::video_row::avatar;

// Measured on a drawing of YouTube's own.
const SIDE: f32 = 12.0;
const LINE: f32 = 20.0;
// Longer texts are cut.
const CLOSED: f32 = 4.0 * LINE;
const AVATAR: f32 = 24.0;
const BESIDE_AVATAR: f32 = 12.0;
const BUTTON: f32 = 40.0;
const ICON: f32 = 17.0;
const ABOVE: f32 = 12.0;
// The line from a comment to its replies: below the picture, and how wide its bend is.
const BELOW_AVATAR: f32 = 6.0;
const BEND: f32 = 18.0;
const THREAD: f32 = 1.5;
const DOT: &str = " · ";

// One comment, ready to be drawn.
pub struct Comment {
    pub id: SharedString,
    pub author: SharedString,
    // The author and the age.
    line: SharedString,
    is_uploader: bool,
    pub avatar: Option<ImageSource>,
    pub channel: Option<String>,
    pinned: Option<SharedString>,
    // Set on the one that a notification led to.
    highlighted: Option<SharedString>,
    is_loved: bool,
    content: RichText,
    pub translation: Option<Translation>,
    likes: Option<SharedString>,
    likes_with_yours: Option<SharedString>,
    pub rating: LikeStatus,
    pub actions: CommentActions,
    // The vote that's on its way.
    pub vote: Option<Rc<()>>,
    // It's on its way out.
    pub is_leaving: bool,
    pub is_open: bool,
    reply_count: ReplyCount,
    has_replies: bool,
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
    Reply,
    More,
}

impl Comment {
    pub fn new(found: Found, level: usize) -> Self {
        let line = [Some(found.author.as_str()), found.published.as_deref()];
        let has_replies = level == 0 && (found.reply_count > 0 || found.replies.is_some());
        Self {
            id: found.id.into(),
            line: line.into_iter().flatten().collect::<Vec<_>>().join(DOT).into(),
            author: found.author.into(),
            is_uploader: found.is_uploader,
            avatar: found.avatar.map(Into::into),
            channel: found.channel_id,
            pinned: found.pinned.map(Into::into),
            highlighted: found.highlighted.map(Into::into),
            is_loved: found.heart.is_some(),
            content: found.content,
            translation: found.translate.map(Into::into),
            likes: found.likes.map(Into::into),
            likes_with_yours: found.likes_with_yours.map(Into::into),
            rating: found.rating,
            actions: found.actions,
            vote: None,
            is_leaving: false,
            is_open: false,
            reply_count: ReplyCount::new(found.reply_count, found.replies_label),
            has_replies,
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

    // One that was just written or deleted counts at once.
    pub fn count_reply(&mut self, is_there: bool) {
        self.reply_count.change(is_there);
        self.has_replies = self.reply_count.count() > 0;
    }

    // Kept with the comment, for when its replies are opened again.
    pub fn keep_reply(&mut self, reply: Found) {
        self.replies.get_or_insert_with(Replies::default).threads.insert(0, reply);
    }

    pub fn forget_reply(&mut self, id: &str) {
        if let Some(replies) = &mut self.replies {
            replies.threads.retain(|reply| reply.id != id);
        }
    }

    pub fn change_reply(&mut self, id: &str, edited: &EditedComment, text: &str) {
        let replies = self.replies.iter_mut().flat_map(|replies| &mut replies.threads);
        for reply in replies.filter(|reply| reply.id == id) {
            reply.content = edited.content.clone();
            if let Some(action) = &mut reply.actions.edit {
                action.text = Some(text.to_owned());
            }
        }
    }

    pub fn change(&mut self, edited: EditedComment, text: String) {
        self.content = edited.content;
        self.translation = None;
        if let Some(action) = &mut self.actions.edit {
            action.text = Some(text);
        }
    }

    pub fn is_yours(&self) -> bool {
        self.actions.edit.is_some() || self.actions.delete.is_some()
    }

    fn has_menu(&self) -> bool {
        self.is_yours() || self.actions.report.is_some()
    }

    pub fn content(&self) -> &RichText {
        &self.content
    }

    pub fn text(&self) -> SharedString {
        self.content.text.clone().into()
    }

    pub fn view(
        &self,
        index: usize,
        // Already open below, so there's no way to them.
        has_replies_below: bool,
        is_signed_in: bool,
        cx: &App,
        on_open: OnOpen,
        on_press: impl Fn(Press, &mut Window, &mut App) + Clone + 'static,
    ) -> Div {
        let theme = cx.global::<Theme>();
        let press = |what: Press| {
            let on_press = on_press.clone();
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| on_press(what, window, cx)
        };
        let like = if self.rating == LikeStatus::Liked { Icon::Liked } else { Icon::Like };
        let dislike = if self.rating == LikeStatus::Disliked { Icon::Disliked } else { Icon::Dislike };
        let end = div().bg(theme.background).pl_1().flex().child("… ").child(
            div().text_color(theme.text_secondary).font_weight(FontWeight::MEDIUM).child(word(Word::ReadMore, cx)),
        );
        let text = rich_text(("comment-text", index).into(), self.shown(), on_open);
        let text = if self.is_open { text } else { text.shortened_with(px(beside(TEXT, CLOSED)), end) };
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
            div().text_size(px(12.0)).line_height(px(LINE)).font_weight(FontWeight::MEDIUM).child(label)
        };
        let is_reply = self.level > 0;
        let replies = (self.has_replies && !has_replies_below).then(|| self.reply_count.label(cx));
        let thread = replies.is_some().then(|| {
            div()
                .absolute()
                .left(px(SIDE + (AVATAR - THREAD) / 2.0))
                .top(px(ABOVE + AVATAR + BELOW_AVATAR))
                .bottom(px(BUTTON / 2.0))
                .w(px(BEND))
                .rounded_bl(px(BEND - 4.0))
                .border_color(theme.outline)
                .border_l(px(THREAD))
                .border_b(px(THREAD))
        });
        let more = self.has_menu().then(|| {
            button(("more-comment", index), Icon::More, word_or(Word::MoreActions, "More", cx), theme)
                .mr(px(-12.0))
                .on_click(press(Press::More))
        });
        // Whoever is signed out is asked to sign in.
        let can_reply = !is_signed_in || self.actions.reply.is_some();
        div()
            .relative()
            .w_full()
            .when(self.is_leaving, |row| row.opacity(0.4))
            .pl(px(SIDE + if is_reply { AVATAR + BESIDE_AVATAR } else { 0.0 }))
            .pr(px(SIDE))
            .pt(px(ABOVE))
            .flex()
            .gap(px(BESIDE_AVATAR))
            .children(thread)
            .child(
                avatar(self.avatar.clone(), AVATAR, theme)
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
                    .children(
                        self.highlighted
                            .clone()
                            .map(|text| div().pb_1().text_size(px(12.0)).text_color(theme.text_secondary).child(text)),
                    )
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
                        label(translation.label(cx))
                            .id(("translate", index))
                            .role(Role::Button)
                            .py_1()
                            .on_click(press(Press::Translate))
                    }))
                    .child(
                        div()
                            .ml(px((ICON - BUTTON) / 2.0))
                            .flex()
                            .items_center()
                            .text_size(px(12.0))
                            .text_color(theme.text_secondary)
                            .child(
                                button(("like-comment", index), like, word(Word::LikeComment, cx), theme)
                                    .on_click(press(Press::Rate(LikeStatus::Liked))),
                            )
                            .children(self.likes())
                            .child(
                                button(("dislike-comment", index), dislike, word(Word::DislikeComment, cx), theme)
                                    .ml_2()
                                    .on_click(press(Press::Rate(LikeStatus::Disliked))),
                            )
                            .when(can_reply, |row| {
                                row.child(
                                    button(("reply", index), Icon::Comment, word(Word::Reply, cx), theme)
                                        .ml_2()
                                        .on_click(press(Press::Reply)),
                                )
                            })
                            .when(self.is_loved, |row| row.child(Icon::Heart.view(14.0, rgb(BRAND)))),
                    )
                    .children(replies.map(|text| {
                        label(text)
                            .id(("replies", index))
                            .role(Role::Button)
                            .aria_label(SharedString::from(format!("Replies to {}", self.author)))
                            .tall(BUTTON)
                            .ml(px(-6.0))
                            .px(px(6.0))
                            .flex()
                            .items_center()
                            .gap_1()
                            .rounded_full()
                            .lights_up(theme)
                            .on_click(press(Press::Replies))
                            .child(Icon::Forward.view(14.0, theme.text))
                    })),
            )
            .children(more)
    }
}

fn button(id: (&'static str, usize), icon: Icon, label: impl Into<SharedString>, theme: &Theme) -> Stateful<Div> {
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
        .lights_up(theme)
        .child(icon.view(ICON, theme.text))
}
