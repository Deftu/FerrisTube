use std::rc::Rc;

use ferristube_backend::{Backend, CommentPages, Translation};
use ferristube_innertube::{CommentAnswer, CommentSource, EditFailure, LikeStatus, Target};
use ferristube_ui::theme::Theme;
use gpui::prelude::*;
use gpui::{
    AnyElement, App, Context, Div, EventEmitter, ImageSource, ListAlignment, ListScrollEvent, ListState, Role,
    ScrollHandle, SharedString, Stateful, Task, Window, div, list, px,
};

use super::comment::{Comment, Press};
use super::replies::{OpenThread, Place};
use crate::account::Deed;
use crate::chips::chips;

const OVERDRAW: f32 = 600.0;
const EARLY: usize = 4;
const SIDE: f32 = 16.0;

pub enum CommentsEvent {
    // What the page shows of them is different now.
    Changed,
    Follow(Target),
    Say(SharedString),
    Needs(Deed),
}

pub struct Comments {
    pub(super) backend: Backend,
    pages: CommentPages,
    pub(super) comments: Vec<Comment>,
    // Its first line has the orders and the box to write in, and its last one is what comes after the comments.
    pub(super) list: ListState,
    order_scroll: ScrollHandle,
    pub(super) thread: Option<OpenThread>,
    load: Option<Task<()>>,
}

impl EventEmitter<CommentsEvent> for Comments {}

impl Comments {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let list = ListState::new(2, ListAlignment::Top, px(OVERDRAW));
        let this = cx.weak_entity();
        list.set_scroll_handler(move |event: &ListScrollEvent, _, cx| {
            if event.visible_range.end + EARLY >= event.count {
                let _ = this.update(cx, Self::load_more);
            }
        });
        Self {
            backend: cx.global::<Backend>().clone(),
            pages: CommentPages::default(),
            comments: Vec::new(),
            list,
            order_scroll: ScrollHandle::new(),
            thread: None,
            load: None,
        }
    }

    // Without a token, there are none, and `reason` says why.
    pub fn open(&mut self, token: Option<String>, reason: Option<String>, cx: &mut Context<Self>) {
        self.pages = CommentPages::new(token);
        self.pages.explain(reason);
        self.start_over(cx);
    }

    fn start_over(&mut self, cx: &mut Context<Self>) {
        self.comments.clear();
        self.list.reset(2);
        self.thread = None;
        self.load = None;
        self.load_more(cx);
        cx.notify();
    }

    fn choose_order(&mut self, chosen: usize, cx: &mut Context<Self>) {
        self.pages.choose_order(chosen);
        self.start_over(cx);
    }

    fn load_more(&mut self, cx: &mut Context<Self>) {
        // A new try after a failure is up to the person.
        if self.load.is_some() || !self.pages.has_more() {
            return;
        }
        self.load_next(cx);
    }

    fn load_next(&mut self, cx: &mut Context<Self>) {
        let Some(token) = self.pages.next_token() else { return };
        let youtube = self.backend.youtube.clone();
        let page = self.backend.run(async move { youtube.comments(CommentSource::Video, &token).await });
        self.load = Some(cx.spawn(async move |this, cx| {
            let page = page.await;
            let _ = this.update(cx, |this, cx| {
                this.load = None;
                if let Some((comments, _)) = this.pages.receive(page) {
                    let (old, added) = (this.comments.len(), comments.len());
                    this.comments.extend(comments.into_iter().map(|comment| Comment::new(comment, 0)));
                    this.list.splice(old + 1..old + 1, added);
                    this.list.remeasure_items(0..1);
                }
                cx.emit(CommentsEvent::Changed);
                cx.notify();
            });
        }));
        cx.notify();
    }

    pub fn title(&self) -> SharedString {
        if self.pages.title.is_empty() { "Comments".into() } else { self.pages.title.clone() }
    }

    // For the page: who wrote the first one, and what.
    pub fn first(&self) -> Option<(Option<ImageSource>, SharedString)> {
        self.comments.first().map(|comment| (comment.avatar.clone(), comment.text()))
    }

    pub fn message(&self) -> Option<SharedString> {
        self.pages.message(self.comments.is_empty())
    }

    pub(super) fn comment_mut(&mut self, place: Place) -> Option<&mut Comment> {
        match place {
            Place::Comment(index) => self.comments.get_mut(index),
            Place::Reply(index) => self.thread.as_mut()?.reply_mut(index),
        }
    }

    fn remeasure(&self, place: Place) {
        match place {
            Place::Comment(index) => {
                self.list.remeasure_items(index + 1..index + 2);
                if let Some(thread) = self.thread.as_ref().filter(|thread| thread.comment == index) {
                    thread.list.remeasure_items(0..1);
                }
            }
            Place::Reply(index) => {
                if let Some(thread) = &self.thread {
                    thread.list.remeasure_items(index + 1..index + 2);
                }
            }
        }
    }

    fn press(&mut self, place: Place, press: Press, cx: &mut Context<Self>) {
        match press {
            Press::Text => {
                if let Some(comment) = self.comment_mut(place) {
                    comment.is_open = !comment.is_open;
                }
                self.remeasure(place);
            }
            Press::Author => {
                if let Some(id) = self.comment_mut(place).and_then(|comment| comment.channel.clone()) {
                    cx.emit(CommentsEvent::Follow(Target::Channel(id)));
                }
            }
            Press::Translate => self.translate(place, cx),
            Press::Rate(wanted) => self.rate(place, wanted, cx),
            Press::Replies => {
                if let Place::Comment(index) = place {
                    self.open_replies(index, cx);
                }
            }
        }
        cx.notify();
    }

    fn translate(&mut self, place: Place, cx: &mut Context<Self>) {
        let translation = self.comment_mut(place).and_then(|comment| comment.translation.as_mut());
        let offer = translation.and_then(Translation::toggle);
        self.remeasure(place);
        let Some(offer) = offer else { return };
        let (youtube, asked) = (self.backend.youtube.clone(), offer.clone());
        let text = self.backend.run(async move { youtube.translate(&asked).await });
        cx.spawn(async move |this, cx| {
            let text = text.await;
            let _ = this.update(cx, |this, cx| {
                let translation = this.comment_mut(place).and_then(|comment| comment.translation.as_mut());
                // Other comments can be in its place by now.
                let Some(translation) = translation.filter(|translation| translation.is_waiting()) else { return };
                if !translation.receive(text) {
                    cx.emit(CommentsEvent::Say("The comment wasn't translated. Try again.".into()));
                }
                this.remeasure(place);
                cx.notify();
            });
        })
        .detach();
    }

    fn rate(&mut self, place: Place, wanted: LikeStatus, cx: &mut Context<Self>) {
        let Some(who) = self.backend.youtube.account().identity() else {
            return cx.emit(CommentsEvent::Needs(Deed::RateComment));
        };
        let Some(comment) = self.comment_mut(place).filter(|comment| comment.vote.is_none()) else { return };
        let before = comment.rating;
        let actions = &comment.actions;
        let action = match (wanted, before == wanted) {
            (LikeStatus::Liked, false) => &actions.like,
            (LikeStatus::Liked, true) => &actions.unlike,
            (_, false) => &actions.dislike,
            (_, true) => &actions.undislike,
        };
        let Some(action) = action.clone() else {
            return cx.emit(CommentsEvent::Say("This comment can't be rated.".into()));
        };
        comment.rating = if before == wanted { LikeStatus::None } else { wanted };
        let vote = Rc::new(());
        comment.vote = Some(vote.clone());
        let youtube = self.backend.youtube.clone();
        let sent = self.backend.run(async move { Ok(youtube.act_on_comment(&who, &action).await) });
        cx.spawn(async move |this, cx| {
            let answer = sent.await.unwrap_or_else(|error| Err(EditFailure::Unclear(error)));
            let trouble = match answer {
                Ok(CommentAnswer::Done(())) => None,
                Ok(CommentAnswer::Refused(Some(reason))) => Some(reason.into()),
                Ok(CommentAnswer::Refused(None)) | Err(EditFailure::Refused(_)) => {
                    Some("Your vote wasn't saved. Try again.".into())
                }
                Err(EditFailure::Unclear(_)) => {
                    Some("YouTube didn't answer, so it's unclear whether your vote was saved.".into())
                }
            };
            let _ = this.update(cx, |this, cx| {
                // Another comment can be in its place by now.
                let is_same = |comment: &&mut Comment| comment.vote.as_ref().is_some_and(|it| Rc::ptr_eq(it, &vote));
                if let Some(comment) = this.comment_mut(place).filter(is_same) {
                    comment.vote = None;
                    if trouble.is_some() {
                        comment.rating = before;
                    }
                }
                if let Some(trouble) = trouble {
                    cx.emit(CommentsEvent::Say(trouble));
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn render_comment(&self, place: Place, cx: &Context<Self>) -> AnyElement {
        let (comment, index) = match place {
            Place::Comment(index) => (self.comments.get(index), index),
            Place::Reply(index) => (self.thread.as_ref().and_then(|thread| thread.reply(index)), index),
        };
        let Some(comment) = comment else { return div().into_any_element() };
        let (opener, presser) = (cx.weak_entity(), cx.weak_entity());
        let on_open = Rc::new(move |target: &Target, _: &mut Window, cx: &mut App| {
            let _ = opener.update(cx, |_, cx| cx.emit(CommentsEvent::Follow(target.clone())));
        });
        let on_press = move |press: Press, _: &mut Window, cx: &mut App| {
            let _ = presser.update(cx, |this, cx| this.press(place, press, cx));
        };
        comment.view(index, self.thread.is_some(), cx.global::<Theme>(), on_open, on_press).into_any_element()
    }

    fn render_head(&self, cx: &Context<Self>) -> Div {
        let theme = cx.global::<Theme>();
        let chooser = cx.weak_entity();
        let chosen = self.pages.orders.iter().position(|order| order.is_current).unwrap_or(0);
        let names = self.pages.orders.iter().map(|order| order.name.clone());
        div()
            .w_full()
            .when(!self.pages.orders.is_empty(), |head| {
                head.child(chips(names, chosen, &self.order_scroll, theme, move |index, _, cx| {
                    let _ = chooser.update(cx, |this, cx| this.choose_order(index, cx));
                }))
            })
            .when(!self.pages.is_turned_off, |head| {
                let write = div()
                    .id("write-comment")
                    .role(Role::Button)
                    .aria_label("Add a comment")
                    .mx(px(SIDE))
                    .my_2()
                    .h(px(40.0))
                    .px_4()
                    .flex()
                    .items_center()
                    .rounded_full()
                    .bg(theme.chip)
                    .text_size(px(14.0))
                    .text_color(theme.text_secondary)
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(CommentsEvent::Needs(Deed::Comment))))
                    .child("Add a comment...");
                head.child(write)
            })
    }

    fn render_end(&self, cx: &Context<Self>) -> Div {
        let theme = cx.global::<Theme>();
        let end = div().w_full().min_h(px(96.0)).flex().flex_col().items_center().justify_center().gap_3();
        let end = end.text_size(px(14.0)).text_color(theme.text_secondary);
        if let Some(message) = self.message() {
            return end.child(message).when(self.pages.has_failed, |end| {
                end.child(again(theme).on_click(cx.listener(|this, _, _, cx| this.load_next(cx))))
            });
        }
        end.when(self.load.is_some(), |end| end.child("Loading..."))
    }

    fn render_line(&self, index: usize, cx: &Context<Self>) -> AnyElement {
        match index.checked_sub(1) {
            None => self.render_head(cx).into_any_element(),
            Some(index) if index < self.comments.len() => self.render_comment(Place::Comment(index), cx),
            Some(_) => self.render_end(cx).into_any_element(),
        }
    }
}

pub(super) fn again(theme: &Theme) -> Stateful<Div> {
    let pressed = theme.chip_hover;
    div()
        .id("try-again")
        .role(Role::Button)
        .aria_label("Try again")
        .h(px(36.0))
        .px_4()
        .flex()
        .items_center()
        .rounded_full()
        .bg(theme.chip)
        .text_color(theme.text)
        .active(move |button| button.bg(pressed))
        .child("Try again")
}

impl Render for Comments {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let below = window.insets().safe_area.bottom;
        let view = div().size_full();
        match &self.thread {
            Some(thread) => view.child(
                list(thread.list.clone(), cx.processor(|this, index: usize, _, cx| this.render_reply_line(index, cx)))
                    .size_full()
                    .pb(below),
            ),
            None => view.child(
                list(self.list.clone(), cx.processor(|this, index: usize, _, cx| this.render_line(index, cx)))
                    .size_full()
                    .pb(below),
            ),
        }
    }
}
