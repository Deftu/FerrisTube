use ferristube_backend::{Backend, unless_offline};
use ferristube_innertube::{CommentSource, PostLink, PostPage as Found};
use ferristube_text as text;
use ferristube_ui::theme::Theme;
use gpui::prelude::*;
use gpui::{
    AnyElement, AnyView, App, Context, Div, Entity, EventEmitter, SharedString, StyleRefinement, Subscription, Task,
    Window, div, px,
};
use log::Level;

use super::PostCard;
use crate::destination::{Destination, PageEvent};
use crate::soon::{message, wide_button};
use crate::top_bar::title_bar;
use crate::watch::{Comments, CommentsEvent};
use crate::wide::page_insets;

// One post, with what people say about it.
pub struct PostPage {
    backend: Backend,
    link: PostLink,
    top: Entity<Top>,
    comments: Entity<Comments>,
    state: State,
    load: Option<Task<()>>,
    _subscriptions: [Subscription; 2],
}

enum State {
    Loading,
    Shown,
    // YouTube says why there's nothing.
    Gone(SharedString),
    Failed,
}

// The post, which scrolls along above its comments.
struct Top(Option<(Entity<PostCard>, [Subscription; 2])>);

impl EventEmitter<PageEvent> for Top {}
impl EventEmitter<PageEvent> for PostPage {}

impl Render for Top {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().w_full().children(self.0.as_ref().map(|(post, _)| post.clone()))
    }
}

impl PostPage {
    pub fn new(link: PostLink, cx: &mut Context<Self>) -> Self {
        let top = cx.new(|_| Top(None));
        let header = AnyView::from(top.clone());
        let comments = cx.new(|cx| Comments::new(cx).below(header, CommentSource::Post));
        let subscriptions = [
            cx.subscribe(&top, |_, _, event: &PageEvent, cx| cx.emit(event.clone())),
            cx.subscribe(&comments, |_, _, event, cx| {
                cx.emit(match event {
                    // Its comments are only there together with the post.
                    CommentsEvent::Changed | CommentsEvent::Retry => return cx.notify(),
                    CommentsEvent::Follow(target) => PageEvent::Go(Destination::of(target)),
                    CommentsEvent::Say(text) => PageEvent::Say(text.clone()),
                    CommentsEvent::Needs(deed) => PageEvent::Needs(*deed),
                    CommentsEvent::Menu(menu) => PageEvent::Menu(menu.clone()),
                    CommentsEvent::Write(writing) => PageEvent::Write(writing.clone()),
                });
            }),
        ];
        let mut this = Self {
            backend: cx.global::<Backend>().clone(),
            link,
            top,
            comments,
            state: State::Loading,
            load: None,
            _subscriptions: subscriptions,
        };
        this.load(cx);
        this
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        self.state = State::Loading;
        let (youtube, link) = (self.backend.youtube.clone(), self.link.clone());
        let page = self.backend.run(async move { youtube.post_page(&link).await });
        self.load = Some(cx.spawn(async move |this, cx| {
            let page = page.await;
            let _ = this.update(cx, |this, cx| {
                match page {
                    Ok(page) => this.set(page, cx),
                    Err(error) => {
                        log::log!(unless_offline(&error, Level::Error), "the post didn't load: {error:#}");
                        this.state = State::Failed;
                    }
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn set(&mut self, page: Found, cx: &mut Context<Self>) {
        let Some(post) = page.post else {
            self.state = State::Gone(page.message.map_or(text::posts::GONE.get().into(), Into::into));
            return;
        };
        self.state = State::Shown;
        let comments = self.comments.downgrade();
        self.top.update(cx, |top, cx| {
            let post = cx.new(|cx| PostCard::new(post, true, cx));
            let subscriptions = [
                cx.subscribe(&post, |_, _, event: &PageEvent, cx| cx.emit(event.clone())),
                // A poll grows once somebody has voted.
                cx.observe(&post, move |_, _, cx| {
                    let _ = comments.update(cx, |comments, cx| {
                        comments.header_changed();
                        cx.notify();
                    });
                }),
            ];
            top.0 = Some((post, subscriptions));
            cx.notify();
        });
        let about = SharedString::from(&self.link.id);
        self.comments.update(cx, |comments, cx| comments.open(about, page.comments, page.message, cx));
    }

    // From the replies to the comments. Returns whether there was a step.
    pub fn has_step(&self, cx: &App) -> bool {
        self.comments.read(cx).has_replies_open()
    }

    pub fn go_back(&mut self, cx: &mut Context<Self>) -> bool {
        self.comments.read(cx).has_replies_open() && self.comments.update(cx, |comments, cx| comments.close_replies(cx))
    }

    fn render_body(&self, theme: &Theme, cx: &Context<Self>) -> AnyElement {
        let middle = |text: SharedString| -> Div { message(None, text, None, theme) };
        match &self.state {
            State::Loading => middle(text::common::LOADING.get().into()).into_any_element(),
            State::Shown => self.comments.clone().cached(StyleRefinement::default().size_full()).into_any_element(),
            State::Gone(text) => middle(text.clone()).into_any_element(),
            State::Failed => {
                let again = wide_button("try-again", text::common::TRY_AGAIN.get(), theme);
                let again = again.on_click(cx.listener(|this, _, _, cx| this.load(cx)));
                middle(text::common::NOT_LOADED.get().into()).child(again).into_any_element()
            }
        }
    }
}

impl Render for PostPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let safe = page_insets(window);
        let theme = cx.global::<Theme>().clone();
        let has_replies = self.comments.read(cx).has_replies_open();
        let title = if has_replies { text::comments::REPLIES } else { text::posts::TITLE };
        let leaver = cx.weak_entity();
        let bar = title_bar(title.get().into(), &theme, move |_, cx| {
            let _ = leaver.update(cx, |this, cx| {
                if !this.go_back(cx) {
                    cx.emit(PageEvent::Leave);
                }
            });
        });
        div()
            .size_full()
            .pt(safe.top)
            .pl(safe.left)
            .pr(safe.right)
            .flex()
            .flex_col()
            .bg(theme.background)
            .child(bar)
            .child(div().flex_1().min_h(px(0.0)).w_full().child(self.render_body(&theme, cx)))
    }
}
