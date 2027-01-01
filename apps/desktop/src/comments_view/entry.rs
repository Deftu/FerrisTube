use std::rc::Rc;
use std::sync::Arc;

use ferristube_backend::{Translation, Word, word};
use ferristube_innertube::{
    Comment, CommentActions, EditedComment, Heart, LikeStatus, MemberBadge, RichText, SuperThanks, Target,
};
use gpui::prelude::*;
use gpui::{
    AnyElement, App, ClickEvent, Div, ElementId, Entity, MouseButton, Pixels, Point, SharedString, Stateful, TextSpot,
    Window, div, px, rgb,
};

use super::branches::{avatar_left, avatar_size, text_left};
use super::composer::Composer;
use super::glide::{Glide, step};
use super::parts::{HEART, STRONG, picture};
use crate::argb::{color, readable_on};
use crate::cards::hides_counts;
use crate::find::Texts;
use crate::form::{reachable, reachable_text};
use crate::icons::Icon;
use crate::member_badge::member_badge;
use crate::motion::Pop;
use crate::rich_text::{LinkedText, OnMenu, OnOpen, rich_text};
use crate::streamer::{Me, YOU, without_me};
use crate::theme::Theme;
use crate::tooltip::tooltip;

const LINE: f32 = 20.0;
const CLAMPED: f32 = 4.0 * LINE;
const GUESSED_HEIGHT: f32 = 98.0;
const MORE: f32 = 32.0;
const GROUP: &str = "comment";

#[derive(Clone, Copy)]
pub enum Press {
    Expand,
    Translate,
    Like,
    Dislike,
    Reply,
    More,
}

type OnPress = Rc<dyn Fn(u64, Press, Point<Pixels>, &mut Window, &mut App)>;

pub struct Handlers {
    pub open: OnOpen,
    pub menu: OnMenu,
    pub press: OnPress,
}

pub struct Entry {
    pub author: SharedString,
    pub actions: CommentActions,
    pub rating: LikeStatus,
    // While a change is on its way to YouTube.
    pub is_busy: bool,
    pub pop: Pop,
    channel: Option<Target>,
    avatar: Option<SharedString>,
    published: Option<SharedString>,
    likes: Option<SharedString>,
    likes_with_yours: Option<SharedString>,
    content: RichText,
    pub translation: Option<Translation>,
    highlighted: Option<SharedString>,
    thanks: Option<SuperThanks>,
    level: usize,
    is_uploader: bool,
    is_verified: bool,
    member: Option<MemberBadge>,
    pinned: Option<SharedString>,
    heart: Option<HeartBadge>,
    is_expanded: bool,
    is_long: bool,
    // The last height it had, even after a change, so the page moves as little as possible.
    height: Pixels,
    measured_at: Option<Pixels>,
    glide: Option<Glide>,
    // Written just now, so it fades in.
    is_new: bool,
    // Of the writer.
    has_pictures: bool,
    // As Streamer mode shows it, if that is different.
    disguise: Disguise,
    // Which state of Streamer mode that is for.
    disguised_at: Option<u64>,
}

#[derive(Default, PartialEq)]
struct Disguise {
    is_own: bool,
    content: Option<RichText>,
    pinned: Option<SharedString>,
    has_own_heart: bool,
}

struct HeartBadge {
    avatar: Option<SharedString>,
    label: Option<SharedString>,
}

impl From<Heart> for HeartBadge {
    fn from(heart: Heart) -> Self {
        Self { avatar: heart.avatar.map(Into::into), label: heart.label.map(Into::into) }
    }
}

impl Entry {
    pub fn new(comment: Comment, level: usize) -> Self {
        Self {
            author: comment.author.into(),
            actions: comment.actions,
            rating: comment.rating,
            is_busy: false,
            pop: Pop::default(),
            channel: comment.channel_id.map(Target::Channel),
            avatar: comment.avatar.map(Into::into),
            published: comment.published.map(Into::into),
            likes: comment.likes.map(Into::into),
            likes_with_yours: comment.likes_with_yours.map(Into::into),
            content: comment.content,
            translation: comment.translate.map(Into::into),
            highlighted: comment.highlighted.map(Into::into),
            thanks: comment.thanks,
            level,
            is_uploader: comment.is_uploader,
            is_verified: comment.is_verified,
            member: comment.member,
            pinned: comment.pinned.map(Into::into),
            heart: comment.heart.map(Into::into),
            is_expanded: false,
            is_long: false,
            height: px(GUESSED_HEIGHT),
            measured_at: None,
            glide: None,
            is_new: false,
            has_pictures: true,
            disguise: Disguise::default(),
            disguised_at: None,
        }
    }

    pub fn appear(&mut self, cx: &App) {
        self.glide = Glide::from(px(0.0), cx);
        self.is_new = true;
    }

    // Goes right before something changes its height.
    pub fn glide(&mut self, cx: &App) {
        self.glide = Glide::from(self.height(), cx);
        self.is_new = false;
    }

    pub fn step(&mut self) {
        step(&mut self.glide);
    }

    pub fn is_moving(&self) -> bool {
        self.glide.is_some()
    }

    pub fn settle(&mut self) {
        self.glide = None;
    }

    // How much of a new comment is there.
    pub fn shown(&self) -> f32 {
        match &self.glide {
            Some(glide) if self.is_new => (glide.height() / self.height).min(1.0),
            _ => 1.0,
        }
    }

    pub fn height(&self) -> Pixels {
        self.glide.as_ref().map_or(self.height, Glide::height)
    }

    pub fn show_picture(&mut self, has_pictures: bool) {
        if self.has_pictures != has_pictures {
            self.has_pictures = has_pictures;
            self.measured_at = None;
        }
    }

    // Goes before it's measured. `me` is nothing if nobody has to stay unknown.
    pub fn disguise(&mut self, revision: u64, me: Option<&Me>) {
        if self.disguised_at == Some(revision) {
            return;
        }
        self.disguised_at = Some(revision);
        let disguise = me.map(|me| {
            let is_by_channel = matches!(&self.channel, Some(Target::Channel(id)) if me.has_channel(id));
            let label = self.heart.as_ref().and_then(|heart| heart.label.as_ref());
            Disguise {
                // Only the writer can edit it.
                is_own: self.actions.edit.is_some() || is_by_channel || me.has_name(&self.author),
                content: without_me(self.current(), me),
                pinned: self.pinned.as_ref().and_then(|label| me.leave_out(label)).map(Into::into),
                has_own_heart: label.is_some_and(|label| me.is_in(label)),
            }
        });
        let disguise = disguise.unwrap_or_default();
        if self.disguise != disguise {
            self.disguise = disguise;
            self.measured_at = None;
        }
    }

    // The original, or the translation.
    fn current(&self) -> &RichText {
        self.translation.as_ref().and_then(Translation::shown).unwrap_or(&self.content)
    }

    fn shown_content(&self) -> &RichText {
        self.disguise.content.as_ref().unwrap_or_else(|| self.current())
    }

    // For when another text shows.
    pub fn retell(&mut self) {
        self.disguised_at = None;
        self.measured_at = None;
    }

    pub fn is_measured(&self, width: Pixels) -> bool {
        self.measured_at == Some(width)
    }

    pub fn set_height(&mut self, height: Pixels, width: Pixels) {
        self.height = height;
        self.measured_at = Some(width);
        if let Some(glide) = &mut self.glide {
            glide.go(height);
        }
    }

    pub fn toggle(&mut self, cx: &App) {
        self.glide(cx);
        self.is_expanded = !self.is_expanded;
        self.measured_at = None;
    }

    pub fn change(&mut self, edited: EditedComment) {
        self.content = edited.content;
        self.translation = None;
        if let Some(published) = edited.published {
            self.published = Some(published.into());
        }
        self.retell();
    }

    pub fn set_text_height(&mut self, height: Pixels) {
        self.is_long = height > px(CLAMPED);
    }

    pub fn text_width(&self, width: Pixels) -> Pixels {
        width - px(text_left(self.level, self.has_pictures))
    }

    pub fn text(&self) -> Arc<str> {
        self.current().text.clone()
    }

    // Goes after `disguise`.
    pub fn tell(&self, spot: TextSpot, texts: &mut Texts) {
        if !self.disguise.is_own {
            texts.add_at(spot, &self.author);
        }
        texts.add_at(spot, &self.shown_content().text.clone().into());
    }

    pub fn is_folded(&self) -> bool {
        self.is_long && !self.is_expanded
    }

    pub fn measured_text(&self, on_open: &OnOpen) -> Div {
        styled(rich_text("measured-text".into(), self.shown_content(), on_open.clone()))
    }

    // `key` sets this comment's elements apart from the others in the list. With an `editor` it's drawn instead of
    // the text.
    pub fn render(
        &self,
        key: u64,
        handlers: &Handlers,
        is_signed_in: bool,
        editor: Option<Entity<Composer>>,
        cx: &App,
    ) -> Div {
        let theme = cx.global::<Theme>();
        let row = div()
            .group(GROUP)
            .relative()
            .w_full()
            .flex()
            .pl(px(avatar_left(self.level)))
            .gap_4()
            .when(self.has_pictures, |row| row.child(self.render_avatar(key, handlers, theme)));
        let column = div().flex_1().min_w_0().flex().flex_col().items_start();
        if let Some(editor) = editor {
            return row.child(column.child(div().w_full().child(editor)));
        }
        let id = named("comment-text", key);
        let text = styled(rich_text(id, self.shown_content(), handlers.open.clone()).on_menu(handlers.menu.clone()));
        let text = text.when(self.is_long && !self.is_expanded, |text| text.max_h(px(CLAMPED)).overflow_hidden());
        let toggle = self.is_long.then(|| {
            reachable_text(div().id(named("read-more", key)), theme.text)
                .mt_1()
                .cursor_pointer()
                .text_size(px(14.0))
                .line_height(px(LINE))
                .font_weight(STRONG)
                .text_color(theme.text_secondary)
                .hover(|style| style.underline())
                .child(word(if self.is_expanded { Word::ReadLess } else { Word::ReadMore }, cx))
                .on_click(press(key, Press::Expand, handlers))
        });
        let translate = self.translation.as_ref().map(|translation| {
            reachable_text(div().id(named("translate", key)), theme.text)
                .mt_1()
                .cursor_pointer()
                .text_size(px(14.0))
                .line_height(px(LINE))
                .font_weight(STRONG)
                .text_color(theme.text_secondary)
                .hover(|style| style.underline())
                .child(translation.label(cx))
                .on_click(press(key, Press::Translate, handlers))
        });
        row.child(
            column
                .children(self.highlighted.clone().map(|label| highlighted(label, theme)))
                .children(self.disguise.pinned.clone().or(self.pinned.clone()).map(|label| pinned(label, theme)))
                .child(self.render_author(key, handlers, theme, cx))
                .children(self.thanks.as_ref().map(|thanks| render_thanks(thanks, theme)))
                .child(text.w_full())
                .children(toggle)
                .children(translate)
                .child(self.render_toolbar(key, handlers, is_signed_in, hides_counts(cx), theme, cx)),
        )
        .when(is_signed_in, |row| row.child(render_more(key, handlers, theme)))
    }

    fn opens_channel(&self, element: Stateful<Div>, handlers: &Handlers) -> Stateful<Div> {
        let Some(channel) = self.channel.clone() else { return element };
        let (on_open, on_menu, target) = (handlers.open.clone(), handlers.menu.clone(), channel.clone());
        element.cursor_pointer().on_click(move |_, window, cx| on_open(&channel, window, cx)).on_mouse_down(
            MouseButton::Right,
            move |event, window, cx| {
                cx.stop_propagation();
                on_menu(&target, event.position, window, cx);
            },
        )
    }

    fn render_avatar(&self, key: u64, handlers: &Handlers, theme: &Theme) -> Stateful<Div> {
        let photo = self.avatar.clone().filter(|_| !self.disguise.is_own);
        let avatar = picture(photo, avatar_size(self.level), theme).id(named("avatar", key));
        self.opens_channel(avatar, handlers)
    }

    fn render_author(&self, key: u64, handlers: &Handlers, theme: &Theme, cx: &App) -> Div {
        let name = self
            .opens_channel(div().id(named("author", key)), handlers)
            .min_w_0()
            .h(px(LINE))
            .flex()
            .items_center()
            .gap_1()
            .font_weight(STRONG)
            .when(self.is_uploader, |name| {
                name.px(px(6.0)).rounded_full().bg(theme.inverse).text_color(theme.inverse_text)
            })
            .child(div().truncate().child(if self.disguise.is_own { YOU.into() } else { self.author.clone() }))
            .when(self.is_verified && self.is_uploader, |name| {
                name.child(Icon::Verified.view(12.0, theme.inverse_text))
            })
            .when(self.is_verified && !self.is_uploader, |name| {
                name.child(Icon::Check.view(12.0, theme.text_secondary))
            });
        let published = self.published.clone();
        div()
            .max_w_full()
            .mb(px(2.0))
            .flex()
            .items_center()
            .gap_1()
            .text_size(px(12.0))
            .line_height(px(18.0))
            .pr(px(MORE))
            .child(name)
            .children(self.member.as_ref().and_then(|badge| member_badge(named("member", key), badge, theme, cx)))
            .children(published.map(|time| div().flex_none().text_color(theme.text_secondary).child(time)))
    }

    fn render_toolbar(
        &self,
        key: u64,
        handlers: &Handlers,
        is_signed_in: bool,
        has_no_counts: bool,
        theme: &Theme,
        cx: &App,
    ) -> Div {
        let (is_liked, is_disliked) = (self.rating == LikeStatus::Liked, self.rating == LikeStatus::Disliked);
        let count = if is_liked { self.likes_with_yours.clone() } else { self.likes.clone() };
        let button = |name, icon: AnyElement, label: Word, action| {
            let (hover, pressed) = (theme.chip_hover, theme.text.opacity(0.3));
            reachable(div().id(named(name, key)), theme.text)
                .size(px(32.0))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .rounded_full()
                .cursor_pointer()
                .hover(move |style| style.bg(hover))
                .active(move |style| style.bg(pressed))
                .tooltip(tooltip(word(label, cx)))
                .child(icon)
                .on_click(press(key, action, handlers))
        };
        let (like, like_label) = if is_liked { (Icon::Liked, Word::Unlike) } else { (Icon::Like, Word::LikeComment) };
        let (dislike, dislike_label) =
            if is_disliked { (Icon::Disliked, Word::RemoveDislike) } else { (Icon::Dislike, Word::DislikeComment) };
        let like = self.pop.view(like.view(18.0, theme.text), named("pop", key));
        let dislike = dislike.view(18.0, theme.text).into_any_element();
        let (hover, pressed) = (theme.chip_hover, theme.text.opacity(0.3));
        let actions = &self.actions;
        div()
            .mt_1()
            .ml(px(-8.0))
            .flex()
            .items_center()
            .text_size(px(12.0))
            .line_height(px(18.0))
            .when(!is_signed_in || actions.like.is_some(), |bar| {
                bar.child(button("like", like, like_label, Press::Like))
            })
            .children(
                count
                    .filter(|_| !has_no_counts)
                    .map(|count| div().mr_2().text_color(theme.text_secondary).child(count)),
            )
            .when(!is_signed_in || actions.dislike.is_some(), |bar| {
                bar.child(button("dislike", dislike, dislike_label, Press::Dislike))
            })
            .children(self.heart.as_ref().map(|heart| heart.render(key, self.disguise.has_own_heart, theme)))
            .when(!is_signed_in || actions.reply.is_some(), |bar| {
                bar.child(
                    reachable(div().id(named("reply", key)), theme.text)
                        .h(px(32.0))
                        .ml_2()
                        .px_3()
                        .flex()
                        .items_center()
                        .rounded_full()
                        .cursor_pointer()
                        .font_weight(STRONG)
                        .hover(move |style| style.bg(hover))
                        .active(move |style| style.bg(pressed))
                        .child(word(Word::Reply, cx))
                        .on_click(press(key, Press::Reply, handlers)),
                )
            })
            .min_h(px(32.0))
    }
}

impl HeartBadge {
    fn render(&self, key: u64, is_hidden: bool, theme: &Theme) -> Stateful<Div> {
        let (avatar, label) = if is_hidden { (None, None) } else { (self.avatar.clone(), self.label.clone()) };
        let heart = div()
            .absolute()
            .left(px(17.0))
            .top(px(16.0))
            .child(Icon::Heart.view(17.0, theme.background))
            .child(div().absolute().left(px(2.0)).top(px(2.0)).child(Icon::Heart.view(13.0, rgb(HEART))));
        div()
            .id(named("heart", key))
            .relative()
            .size(px(36.0))
            .ml_2()
            .p(px(5.0))
            .flex_none()
            .when_some(label, |badge, label| badge.tooltip(tooltip(label)))
            .child(picture(avatar, 26.0, theme))
            .child(heart)
    }
}

fn named(name: &'static str, key: u64) -> ElementId {
    ElementId::NamedInteger(name.into(), key)
}

fn press(
    key: u64,
    action: Press,
    handlers: &Handlers,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static + use<> {
    let press = handlers.press.clone();
    move |event, window, cx| press(key, action, event.position(), window, cx)
}

fn render_more(key: u64, handlers: &Handlers, theme: &Theme) -> Stateful<Div> {
    let (hover, pressed) = (theme.chip, theme.chip_hover);
    reachable(div().id(named("comment-more", key)), theme.text)
        .absolute()
        .top_0()
        .right_0()
        .size(px(MORE))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .cursor_pointer()
        .invisible()
        .group_hover(GROUP, |style| style.visible())
        .hover(move |style| style.bg(hover))
        .active(move |style| style.bg(pressed))
        .child(Icon::More.view(24.0, theme.text))
        .on_click(press(key, Press::More, handlers))
}

fn styled(text: LinkedText) -> Div {
    div().text_size(px(14.0)).line_height(px(LINE)).child(text)
}

fn highlighted(label: SharedString, theme: &Theme) -> Div {
    let label = div().px_1().rounded(px(2.0)).bg(theme.chip).text_color(theme.text_secondary).child(label);
    div().mb_2().flex().text_size(px(12.0)).line_height(px(18.0)).font_weight(STRONG).child(label)
}

fn render_thanks(thanks: &SuperThanks, theme: &Theme) -> Div {
    let (fill, text) = match thanks.color {
        Some(fill) => (color(fill), color(thanks.text_color.unwrap_or_else(|| readable_on(fill)))),
        None => (theme.chip, theme.text),
    };
    let amount = div()
        .h(px(24.0))
        .pl(px(6.0))
        .pr_2()
        .flex()
        .items_center()
        .gap_1()
        .rounded_full()
        .bg(fill)
        .text_color(text)
        .child(Icon::HeartOutline.view(16.0, text))
        .child(thanks.amount.clone());
    div().pt_1().pb(px(6.0)).flex().text_size(px(12.0)).line_height(px(18.0)).font_weight(STRONG).child(amount)
}

fn pinned(label: SharedString, theme: &Theme) -> Div {
    div()
        .mb_2()
        .flex()
        .items_center()
        .gap_1()
        .text_size(px(12.0))
        .line_height(px(18.0))
        .text_color(theme.text_secondary)
        .child(Icon::Pin.view(12.0, theme.text_secondary))
        .child(label)
}
