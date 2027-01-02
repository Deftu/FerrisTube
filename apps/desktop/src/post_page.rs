use std::mem::{replace, take};
use std::rc::Rc;

use ferristube_innertube::{CommentSource, PostLink, PostPage};
use gpui::prelude::*;
use gpui::{
    App, Context, Div, Entity, EventEmitter, Pixels, ScrollHandle, Subscription, Task, TextSpot, Window, div, point, px,
};

use crate::autoscroll::Scroller;
use crate::backend::{Backend, unless_offline};
use crate::browser::open_in_browser;
use crate::buttons::pill;
use crate::cards::{RADIUS, failure, notice};
use crate::comments_view::{COMMENT, CommentsEvent, CommentsView};
use crate::extensions::{Extensions, hides};
use crate::feed_view::MARGIN;
use crate::find::{Findable, More, Texts};
use crate::guide::page_width;
use crate::icons::Icon;
use crate::navigation::PageEvent;
use crate::placeholder::{bar, circle};
use crate::post_card::{POST_WIDTH, PostCard, post_card};
use crate::rich_text::follow;
use crate::scrollbar::page_scrollbar;
use crate::shelf::{Filling, HasShelf, Shelf};
use crate::streamer::is_hidden_channel;
use crate::theme::Theme;
use ferristube_tidy::Part;
use log::Level;

const AVATAR: f32 = 40.0;
// Of a post that nobody has seen yet.
const PICTURE: f32 = 360.0;
const POST: TextSpot = TextSpot { part: "open-post", row: 0 };

// One post, with what people say about it.
pub struct PostView {
    backend: Backend,
    link: Option<PostLink>,
    post: Option<Rc<PostCard>>,
    title: Option<String>,
    message: Option<String>,
    has_failed: bool,
    load: Option<Task<()>>,
    comments: Entity<CommentsView>,
    scroll: ScrollHandle,
    kept: Shelf<Kept>,
    _comments: Subscription,
    _extensions: Subscription,
}

// A post as somebody left it, for when they come back.
struct Kept {
    link: PostLink,
    post: Rc<PostCard>,
    title: Option<String>,
    comments: (Entity<CommentsView>, Subscription),
    scroll: ScrollHandle,
}

impl EventEmitter<PageEvent> for PostView {}

impl HasShelf for PostView {
    fn filling(&self, cx: &App) -> Filling {
        self.kept.filling(|kept| !kept.comments.0.read(cx).has_draft(cx))
    }

    fn drop_page(&mut self, used: u64, _: &mut Context<Self>) {
        self.kept.drop_page(used);
    }
}

fn new_comments(cx: &mut Context<PostView>) -> (Entity<CommentsView>, Subscription) {
    let comments = cx.new(|cx| CommentsView::new(cx).about(CommentSource::Post, cx));
    let events = cx.subscribe(&comments, |_, _, event, cx| match event {
        CommentsEvent::Open(target) => follow(target, cx),
        CommentsEvent::Notice(text) => cx.emit(PageEvent::Notice(text.clone())),
        CommentsEvent::Menu(menu) => cx.emit(PageEvent::Menu(menu.clone())),
        CommentsEvent::SignIn => cx.emit(PageEvent::SignIn),
        CommentsEvent::Reveal(_) => {}
    });
    (comments, events)
}

impl PostView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let (comments, events) = new_comments(cx);
        Self {
            backend: cx.global::<Backend>().clone(),
            link: None,
            post: None,
            title: None,
            message: None,
            has_failed: false,
            load: None,
            comments,
            scroll: ScrollHandle::new(),
            kept: Shelf::default(),
            _comments: events,
            _extensions: cx.observe_global::<Extensions>(|_, cx| cx.notify()),
        }
    }

    // Keeps what is already there if the same one is opened again.
    pub fn open(&mut self, link: PostLink, cx: &mut Context<Self>) {
        let is_there = self.link.as_ref() == Some(&link) && !self.has_failed;
        if is_there {
            return;
        }
        self.keep(cx);
        if let Some(Kept { link, post, title, comments, scroll }) = self.kept.take(|kept| kept.link == link) {
            self.load = None;
            self.has_failed = false;
            self.message = None;
            (self.link, self.post, self.title, self.scroll) = (Some(link), Some(post), title, scroll);
            (self.comments, self._comments) = comments;
            cx.notify();
            return;
        }
        self.link = Some(link);
        self.scroll.set_offset(point(px(0.0), px(0.0)));
        self.load(cx);
    }

    fn keep(&mut self, cx: &mut Context<Self>) {
        let Some((link, post)) = self.link.take().zip(self.post.take()) else { return };
        let (comments, events) = new_comments(cx);
        let comments = (replace(&mut self.comments, comments), replace(&mut self._comments, events));
        self.kept.push(Kept { link, post, title: self.title.take(), comments, scroll: take(&mut self.scroll) });
    }

    // For when someone else is signed in, or nobody.
    pub fn forget(&mut self, cx: &mut Context<Self>) {
        self.kept.clear();
        self.link = None;
        self.post = None;
        self.load = None;
        self.comments.update(cx, |comments, cx| comments.open(None, cx));
    }

    pub fn title(&self, cx: &App) -> Option<&str> {
        let post = self.post.as_ref()?;
        if is_hidden_channel(post.channel_id.as_ref(), cx) { Some("Your post") } else { self.title.as_deref() }
    }

    pub fn is_waiting(&self) -> bool {
        self.post.is_none()
    }

    pub fn scroller(&self) -> Scroller {
        Scroller::Page(self.scroll.clone())
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        let Some(link) = self.link.clone() else { return };
        self.post = None;
        self.message = None;
        self.has_failed = false;
        self.comments.update(cx, |comments, cx| comments.open(None, cx));
        let youtube = self.backend.youtube.clone();
        let page = self.backend.run(async move { youtube.post_page(&link).await });
        self.load = Some(cx.spawn(async move |this, cx| {
            let page = page.await;
            let _ = this.update(cx, |this, cx| {
                this.load = None;
                match page {
                    Ok(page) => this.set(page, cx),
                    Err(error) => {
                        log::log!(unless_offline(&error, Level::Error), "the post didn't load: {error:#}");
                        this.has_failed = true;
                    }
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn set(&mut self, page: PostPage, cx: &mut Context<Self>) {
        self.post = page.post.map(|post| Rc::new(PostCard::from(post)));
        if let Some(post) = &self.post {
            post.unfold();
            self.title = Some(format!("Post by {}", post.author));
        }
        self.comments.update(cx, |comments, cx| {
            comments.open(page.comments, cx);
            comments.explain(page.message.clone());
        });
        self.message = page.message;
    }
}

fn placeholder(theme: &Theme) -> Div {
    let text = div()
        .flex_1()
        .min_w_0()
        .child(bar(0.3, 14.0, 20.0, theme))
        .child(bar(0.9, 14.0, 28.0, theme))
        .child(bar(0.7, 14.0, 20.0, theme))
        .child(div().mt_3().w_full().h(px(PICTURE)).rounded(px(RADIUS)).bg(theme.chip));
    let card = div().w_full().p_4().rounded(px(RADIUS)).border_1().border_color(theme.outline);
    card.flex().gap_4().child(circle(AVATAR, theme)).child(text)
}

impl Findable for PostView {
    fn texts(&mut self, texts: &mut Texts, cx: &mut Context<Self>) {
        let Some(post) = &self.post else { return };
        post.tell(POST, texts, cx);
        if !hides(Part::Comments, cx) {
            self.comments.update(cx, |comments, cx| comments.tell(texts, cx));
        }
    }

    fn scrollers(&self, _: TextSpot, _: &Context<Self>) -> Vec<Scroller> {
        vec![self.scroller()]
    }

    fn show(&mut self, spot: TextSpot, _: &mut Window, cx: &mut Context<Self>) -> Option<Pixels> {
        let is_comment = spot.part == COMMENT;
        is_comment.then(|| self.comments.update(cx, |comments, cx| comments.show_comment(spot, cx)))?
    }

    fn unfold(&mut self, spot: TextSpot, _: &mut Window, cx: &mut Context<Self>) {
        match &self.post {
            Some(post) if spot == POST => post.unfold(),
            _ => self.comments.update(cx, |comments, cx| comments.unfold_comment(spot, cx)),
        }
        cx.notify();
    }

    fn more(&self, cx: &Context<Self>) -> More {
        if hides(Part::Comments, cx) { More::Nothing } else { self.comments.read(cx).what_follows() }
    }

    fn load_next(&mut self, cx: &mut Context<Self>) {
        self.comments.update(cx, |comments, cx| comments.load_next_page(cx));
    }
}

impl Render for PostView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = div().relative().size_full();
        let theme = cx.global::<Theme>();
        let width = (page_width(window, cx) - 2.0 * MARGIN).min(POST_WIDTH);
        let Some(post) = &self.post else {
            let is_loading = self.load.is_some() && !self.has_failed;
            if is_loading {
                let column = div().w(px(width)).mx_auto().py(px(MARGIN)).child(placeholder(theme));
                return page.overflow_hidden().child(column);
            }
            let middle = page.flex().items_center().justify_center();
            if self.has_failed {
                let message = "This post didn't load. Check your internet connection.";
                return middle.child(failure(message, theme, cx, Self::load));
            }
            let message = self.message.clone().unwrap_or_else(|| "This post isn't available".to_owned());
            let url = self.link.as_ref().map(PostLink::url).unwrap_or_default();
            let button = pill("post-outside", theme)
                .mt_2()
                .child("Open in browser")
                .child(Icon::External.view(20.0, theme.text))
                .on_click(move |_, _, cx| open_in_browser(&url, cx));
            return middle.child(notice(message.into(), None, theme).child(button));
        };
        let comments = (!hides(Part::Comments, cx)).then(|| self.comments.clone());
        let column = div()
            .w(px(width))
            .mx_auto()
            .py(px(MARGIN))
            .child(post_card("post", post, width, theme, cx).text_spot(POST))
            .children(comments);
        let content =
            div().id("post-page").size_full().overflow_y_scroll().restrict_scroll_to_axis().track_scroll(&self.scroll);
        page.child(content.child(column)).children(page_scrollbar(&self.scroller(), cx))
    }
}
