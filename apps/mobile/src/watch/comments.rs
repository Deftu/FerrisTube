use std::rc::Rc;

use ferristube_backend::{Backend, CommentPages, Translation, short};
use ferristube_innertube::{CommentBox, CommentSource, EditFailure, LikeStatus, RichText, Target, plain_digit};
use ferristube_ui::theme::Theme;
use gpui::prelude::*;
use gpui::{
    AnyElement, AnyView, App, Context, Div, EventEmitter, ImageSource, ListAlignment, ListScrollEvent, ListState, Role,
    ScrollHandle, SharedString, Stateful, Subscription, Task, Window, div, list, px,
};

use super::comment::{Comment, Press};
use super::replies::{OpenThread, Place};
use crate::account::Deed;
use crate::chips::chips;
use crate::drafts::Writing;
use crate::letters::Grows;
use crate::press::Touchable;
use crate::rating::trouble;
use crate::sheet::Menu;
use crate::wide::{READ, margin};

const OVERDRAW: f32 = 600.0;
const EARLY: usize = 4;
// Below a page of its own. The small player mustn't cover the last one for good.
const LAST_SPACE: f32 = 140.0;

pub enum CommentsEvent {
    // What the page shows of them is different now.
    Changed,
    Follow(Target),
    Say(SharedString),
    Needs(Deed),
    Menu(Menu),
    Write(Box<Writing>),
    // The page that knows where they are has to be loaded again.
    Retry,
}

// Of the page that says where the comments are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum About {
    Waiting,
    Failed,
    Known,
}

pub struct Comments {
    pub(super) backend: Backend,
    pub(super) source: CommentSource,
    // The video or post that they are about.
    pub(super) about: SharedString,
    // Above everything else, as the post itself.
    header: Option<AnyView>,
    page: About,
    pub(super) pages: CommentPages,
    // Where the person can write one, once the first page is there.
    pub(super) own_box: Option<CommentBox>,
    // Written here, so that they don't come a second time with a later page.
    pub(super) posted: Vec<SharedString>,
    pub(super) comments: Vec<Comment>,
    // Its first line has the orders and the box to write in, and its last one is what comes after the comments.
    pub(super) list: ListState,
    order_scroll: ScrollHandle,
    pub(super) thread: Option<OpenThread>,
    load: Option<Task<()>>,
    _drafts: [Subscription; 2],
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
            source: CommentSource::Video,
            about: SharedString::default(),
            header: None,
            page: About::Known,
            pages: CommentPages::default(),
            own_box: None,
            posted: Vec::new(),
            comments: Vec::new(),
            list,
            order_scroll: ScrollHandle::new(),
            thread: None,
            load: None,
            _drafts: Self::follow_drafts(cx),
        }
    }

    // The header scrolls along with them.
    pub fn below(mut self, header: AnyView, source: CommentSource) -> Self {
        self.header = Some(header);
        self.source = source;
        self
    }

    pub fn header_changed(&self) {
        self.list.remeasure_items(0..1);
    }

    // Without a token, there are none, and `reason` says why.
    pub fn open(&mut self, about: SharedString, token: Option<String>, reason: Option<String>, cx: &mut Context<Self>) {
        self.about = about;
        self.page = About::Known;
        self.own_box = None;
        self.posted.clear();
        self.pages = CommentPages::new(token);
        self.pages.explain(reason);
        self.start_over(cx);
    }

    // Until `open` says where they are.
    pub fn wait(&mut self, about: SharedString, cx: &mut Context<Self>) {
        self.open(about, None, None, cx);
        self.page = About::Waiting;
    }

    // Nobody will say it.
    pub fn give_up(&mut self, cx: &mut Context<Self>) {
        self.page = About::Failed;
        self.list.remeasure_items(0..self.list.item_count());
        cx.notify();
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
        let (youtube, source) = (self.backend.youtube.clone(), self.source);
        let page = self.backend.run(async move { youtube.comments(source, &token).await });
        self.load = Some(cx.spawn(async move |this, cx| {
            let page = page.await;
            let _ = this.update(cx, |this, cx| {
                this.load = None;
                if let Some((mut comments, own_box)) = this.pages.receive(page) {
                    this.own_box = own_box.or(this.own_box.take());
                    comments.retain(|comment| !this.posted.iter().any(|posted| *posted == comment.id));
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

    pub fn is_at_top(&self) -> bool {
        let list = self.thread.as_ref().map_or(&self.list, |thread| &thread.list);
        let top = list.logical_scroll_top();
        top.item_ix == 0 && top.offset_in_item <= px(0.0)
    }

    // As short as YouTube writes it.
    pub fn count(&self) -> Option<SharedString> {
        let digits: String = self.pages.title.as_ref()?.chars().map(plain_digit).filter(char::is_ascii_digit).collect();
        digits.parse().ok().map(|count| short(count).into())
    }

    // For the page: who wrote the first one, and what.
    pub fn first(&self) -> Option<(Option<ImageSource>, &RichText)> {
        self.comments.first().map(|comment| (comment.avatar.clone(), comment.content()))
    }

    pub fn message(&self) -> Option<SharedString> {
        match self.page {
            About::Waiting => None,
            About::Failed => Some("Comments didn't load.".into()),
            About::Known => self.pages.message(self.comments.is_empty()),
        }
    }

    pub(super) fn find(&self, id: &str) -> Option<Place> {
        let at = self.comments.iter().position(|comment| comment.id == id).map(Place::Comment);
        at.or_else(|| self.thread.as_ref()?.find(id).map(Place::Reply))
    }

    pub(super) fn comment_mut(&mut self, place: Place) -> Option<&mut Comment> {
        match place {
            Place::Comment(index) => self.comments.get_mut(index),
            Place::Reply(index) => self.thread.as_mut()?.reply_mut(index),
        }
    }

    pub(super) fn remeasure(&self, place: Place) {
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
            Press::Reply => self.start_reply(place, cx),
            Press::More => self.offer(place, cx),
            Press::Replies => {
                if let Place::Comment(index) = place {
                    self.open_replies(index, cx);
                }
            }
        }
        cx.notify();
    }

    fn translate(&mut self, place: Place, cx: &mut Context<Self>) {
        let Some(comment) = self.comment_mut(place) else { return };
        let id = comment.id.clone();
        let offer = comment.translation.as_mut().and_then(Translation::toggle);
        self.remeasure(place);
        let Some(offer) = offer else { return };
        let (youtube, asked) = (self.backend.youtube.clone(), offer.clone());
        let text = self.backend.run(async move { youtube.translate(&asked).await });
        cx.spawn(async move |this, cx| {
            let text = text.await;
            let _ = this.update(cx, |this, cx| {
                let Some(place) = this.find(&id) else { return };
                let translation = this.comment_mut(place).and_then(|comment| comment.translation.as_mut());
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
        let id = comment.id.clone();
        let youtube = self.backend.youtube.clone();
        let sent = self.backend.run(async move { Ok(youtube.act_on_comment(&who, &action).await) });
        cx.spawn(async move |this, cx| {
            let answer = sent.await.unwrap_or_else(|error| Err(EditFailure::Unclear(error)));
            let trouble = trouble(answer, "Couldn't save. Try again.");
            let _ = this.update(cx, |this, cx| {
                // The same comment can have been loaded again.
                let is_same = |comment: &&mut Comment| comment.vote.as_ref().is_some_and(|it| Rc::ptr_eq(it, &vote));
                let place = this.find(&id);
                if let Some(comment) = place.and_then(|place| this.comment_mut(place)).filter(is_same) {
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
        // A comment stands above its replies, and each of them needs a name of its own.
        let (comment, index) = match place {
            Place::Comment(index) => (self.comments.get(index), 2 * index),
            Place::Reply(index) => (self.thread.as_ref().and_then(|thread| thread.reply(index)), 2 * index + 1),
        };
        let Some(comment) = comment else { return div().into_any_element() };
        let (opener, presser) = (cx.weak_entity(), cx.weak_entity());
        let on_open = Rc::new(move |target: &Target, _: &mut Window, cx: &mut App| {
            let _ = opener.update(cx, |_, cx| cx.emit(CommentsEvent::Follow(target.clone())));
        });
        let on_press = move |press: Press, _: &mut Window, cx: &mut App| {
            let _ = presser.update(cx, |this, cx| this.press(place, press, cx));
        };
        let is_signed_in = self.backend.youtube.account().is_signed_in();
        comment.view(index, self.thread.is_some(), is_signed_in, cx, on_open, on_press).into_any_element()
    }

    fn render_head(&self, cx: &Context<Self>) -> Div {
        let theme = cx.global::<Theme>();
        let chooser = cx.weak_entity();
        let chosen = self.pages.orders.iter().position(|order| order.is_current).unwrap_or(0);
        let names = self.pages.orders.iter().map(|order| order.name.clone());
        div().w_full().children(self.header.clone()).when(!self.pages.orders.is_empty(), |head| {
            head.child(chips(names, chosen, &self.order_scroll, theme, move |index, _, cx| {
                let _ = chooser.update(cx, |this, cx| this.choose_order(index, cx));
            }))
        })
    }

    fn render_end(&self, cx: &Context<Self>) -> Div {
        let theme = cx.global::<Theme>();
        let end = div()
            .w_full()
            .when(self.header.is_some(), |end| end.pb(px(LAST_SPACE)))
            .min_h(px(96.0))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_3();
        let end = end.text_size(px(14.0)).text_color(theme.text_secondary);
        if let Some(message) = self.message() {
            return end.child(message).when(self.pages.has_failed || self.page == About::Failed, |end| {
                end.child(again(theme).on_click(cx.listener(|this, _, _, cx| match this.page {
                    About::Failed => cx.emit(CommentsEvent::Retry),
                    _ => this.load_next(cx),
                })))
            });
        }
        end.when(self.load.is_some() || self.page == About::Waiting, |end| end.child("Loading..."))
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
    div()
        .id("try-again")
        .role(Role::Button)
        .aria_label("Try again")
        .tall(36.0)
        .px_4()
        .flex()
        .items_center()
        .rounded_full()
        .bg(theme.chip)
        .text_color(theme.text)
        .lights_up(theme)
        .child("Try again")
}

impl Render for Comments {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // On a page of its own, the bar with the tabs is below.
        let below = if self.header.is_some() { px(0.0) } else { window.insets().safe_area.bottom };
        let side = if self.header.is_some() { margin(READ, window) } else { px(0.0) };
        let field = self
            .render_box(below, cx.global(), cx)
            .map(|field| div().flex_none().w_full().px(side).bg(cx.global::<Theme>().menu).child(field));
        let list = match &self.thread {
            Some(thread) => {
                list(thread.list.clone(), cx.processor(|this, index: usize, _, cx| this.render_reply_line(index, cx)))
            }
            None => list(self.list.clone(), cx.processor(|this, index: usize, _, cx| this.render_line(index, cx))),
        };
        let space = if field.is_some() { px(0.0) } else { below };
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(div().flex_1().min_h_0().w_full().child(list.size_full().px(side).pb(space)))
            .children(field)
    }
}
