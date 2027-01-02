mod branches;
mod composer;
mod entry;
mod find;
mod glide;
mod list;
mod parts;
mod popup;
mod thread;

use std::cell::Cell;
use std::mem::take;
use std::rc::Rc;

use anyhow::Result;
use ferristube_backend::{CommentOrder, CommentPages, Word, word};
use ferristube_innertube::{CommentBox, CommentSource, Comments, EditFailure, Target};
use ferristube_streamer::Cover;
use ferristube_tidy::Part;
use gpui::prelude::*;
use gpui::{
    App, Bounds, ClickEvent, Context, Div, Entity, EventEmitter, Focusable, FontWeight, Pixels, SharedString,
    StyleRefinement, Subscription, Task, Window, canvas, div, point, px,
};

use self::composer::{Composer, ComposerEvent, EmojiShelf, Purpose};
pub use self::find::COMMENT;
use self::list::ThreadList;
use self::parts::{STRONG, picture, spinner, underline};
use self::popup::{Content, Popup};
use crate::backend::Backend;
use crate::cards::hides_counts;
use crate::context_menu::ContextMenu;
use crate::extensions::hides;
use crate::fonts::Headline;
use crate::form::reachable;
use crate::icons::Icon;
use crate::page_menu::{MenuEntry, PageMenu};
use crate::streamer::covers;
use crate::stretch::Stretch;
use crate::theme::Theme;

#[derive(Clone)]
pub enum CommentsEvent {
    Open(Target),
    Notice(SharedString),
    Menu(ContextMenu),
    SignIn,
    // The comment that someone came for begins here in the window.
    Reveal(Pixels),
}

// Where a new comment is written.
struct OwnBox {
    avatar: Option<SharedString>,
    params: Option<String>,
    open: Option<(Entity<Composer>, Subscription)>,
}

pub struct CommentsView {
    backend: Backend,
    source: CommentSource,
    threads: Entity<ThreadList>,
    popup: Entity<Popup>,
    own_box: Option<OwnBox>,
    emojis: Rc<EmojiShelf>,
    own_box_size: Stretch,
    pages: CommentPages,
    order_menu: Entity<PageMenu>,
    order_button: Rc<Cell<Bounds<Pixels>>>,
    // Someone came for the first comment.
    reveals_first: bool,
    load: Option<Task<()>>,
    _threads: Subscription,
}

impl EventEmitter<CommentsEvent> for CommentsView {}

impl CommentsView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Composer::bind_keys(cx);
        let popup = cx.new(Popup::new);
        let threads = cx.new(|cx| ThreadList::new(popup.clone(), cx));
        let subscription = cx.subscribe(&threads, |_, _, event: &CommentsEvent, cx| cx.emit(event.clone()));
        Self {
            backend: cx.global::<Backend>().clone(),
            source: CommentSource::Video,
            threads,
            popup,
            own_box: None,
            emojis: Rc::default(),
            own_box_size: Stretch::default(),
            pages: CommentPages::default(),
            order_menu: cx.new(PageMenu::new),
            order_button: Rc::default(),
            reveals_first: false,
            load: None,
            _threads: subscription,
        }
    }

    pub fn about(mut self, source: CommentSource, cx: &mut Context<Self>) -> Self {
        self.source = source;
        self.threads.update(cx, |threads, _| threads.source = source);
        self
    }

    // Nothing when comments are turned off. Loading waits until the comments come into view.
    pub fn open(&mut self, token: Option<String>, cx: &mut Context<Self>) {
        self.pages = CommentPages::new(token);
        self.reveals_first = false;
        self.own_box = None;
        self.popup.update(cx, Popup::close);
        self.start_over(cx);
    }

    // Loads the comments right away, and asks for the first one to be scrolled to.
    pub fn reveal_first(&mut self, cx: &mut Context<Self>) {
        self.reveals_first = true;
        self.load_more(cx);
    }

    pub fn are_turned_off(&self) -> bool {
        self.pages.is_turned_off
    }

    // Why there are none.
    pub fn explain(&mut self, message: Option<String>) {
        self.pages.explain(message);
    }

    // Whether something that somebody has written here would be lost with it.
    pub fn has_draft(&self, cx: &App) -> bool {
        let own_box = self.own_box.as_ref().and_then(|own_box| own_box.open.as_ref());
        own_box.is_some_and(|(composer, _)| composer.read(cx).has_draft(cx)) || self.threads.read(cx).has_draft(cx)
    }

    fn start_over(&mut self, cx: &mut Context<Self>) {
        self.threads.update(cx, |threads, cx| threads.clear(cx));
        self.order_menu.update(cx, PageMenu::drop_entries);
        self.load = None;
        cx.notify();
    }

    fn choose_order(&mut self, chosen: usize, cx: &mut Context<Self>) {
        self.pages.choose_order(chosen);
        self.start_over(cx);
    }

    fn load_more(&mut self, cx: &mut Context<Self>) {
        if self.load.is_some() {
            return;
        }
        let Some(token) = self.pages.next_token() else { return };
        let (youtube, source) = (self.backend.youtube.clone(), self.source);
        let page = self.backend.run(async move { youtube.comments(source, &token).await });
        self.load = Some(cx.spawn(async move |this, cx| {
            let page = page.await;
            let _ = this.update(cx, |this, cx| this.receive(page, cx));
        }));
        cx.notify();
    }

    fn receive(&mut self, page: Result<Comments>, cx: &mut Context<Self>) {
        self.load = None;
        if let Some((comments, own_box)) = self.pages.receive(page) {
            if let Some(own_box) = own_box {
                self.set_own_box(own_box, cx);
            }
            let reveals_first = take(&mut self.reveals_first);
            self.threads.update(cx, |threads, cx| {
                threads.reveals_first = reveals_first;
                threads.extend(comments, cx);
            });
        }
        cx.notify();
    }

    // Another order brings the box again. What was typed stays.
    fn set_own_box(&mut self, CommentBox { avatar, params, emojis }: CommentBox, cx: &mut Context<Self>) {
        if params.is_none() && self.is_signed_in() {
            self.own_box = None;
            return;
        }
        let avatar = avatar.map(SharedString::from);
        self.emojis = Rc::new(EmojiShelf::new(emojis));
        self.threads.update(cx, |threads, _| {
            threads.avatar.clone_from(&avatar);
            threads.emojis = self.emojis.clone();
        });
        let open = self.own_box.take().and_then(|own_box| own_box.open);
        self.own_box = Some(OwnBox { avatar, params, open });
    }

    fn is_signed_in(&self) -> bool {
        self.backend.youtube.account().is_signed_in()
    }

    fn start_comment(&mut self, event: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_signed_in() {
            let this = cx.weak_entity();
            let on_choice = move |_, _: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |_, cx| cx.emit(CommentsEvent::SignIn));
            };
            let position = event.position() + point(px(-24.0), px(20.0));
            self.popup.update(cx, |popup, cx| popup.open(Content::SignIn, position, on_choice, window, cx));
            return;
        }
        let Some(own_box) = &mut self.own_box else { return };
        let avatar = own_box.avatar.clone();
        let emojis = self.emojis.clone();
        let composer = cx.new(|cx| Composer::new(Purpose::Comment, "", avatar, emojis, cx));
        window.focus(&composer.focus_handle(cx), cx);
        let events = cx.subscribe(&composer, |this, _, event, cx| match event {
            ComposerEvent::Cancel => this.close_own_box(cx),
            ComposerEvent::Send(text) => this.post(text.clone(), cx),
        });
        own_box.open = Some((composer, events));
        self.own_box_size.start(cx);
        cx.notify();
    }

    fn close_own_box(&mut self, cx: &mut Context<Self>) {
        if let Some(own_box) = &mut self.own_box {
            own_box.open = None;
            self.own_box_size.start(cx);
        }
        cx.notify();
    }

    fn post(&mut self, text: String, cx: &mut Context<Self>) {
        let Some(OwnBox { params: Some(params), open: Some((composer, _)), .. }) = &self.own_box else { return };
        let (params, composer) = (params.clone(), composer.downgrade());
        let youtube = self.backend.youtube.clone();
        let Some(who) = youtube.account().identity() else { return };
        let sent = self.backend.run(async move { Ok(youtube.post_comment(&who, &params, &text).await) });
        cx.spawn(async move |this, cx| {
            let answer = sent.await.unwrap_or_else(|error| Err(EditFailure::Unclear(error)));
            let _ = this.update(cx, |this, cx| {
                // The box is gone once another video is open.
                let Some(composer) = composer.upgrade() else { return };
                match Purpose::Comment.outcome(answer) {
                    Ok(comment) => {
                        this.close_own_box(cx);
                        match comment {
                            Some(comment) => {
                                this.threads.update(cx, |threads, cx| threads.put_first(comment, cx));
                            }
                            None => cx.emit(CommentsEvent::Notice("Your comment was posted.".into())),
                        }
                    }
                    Err(notice) => {
                        composer.update(cx, Composer::has_failed);
                        cx.emit(CommentsEvent::Notice(notice));
                    }
                }
            });
        })
        .detach();
    }

    fn render_own_box(&self, own_box: &OwnBox, theme: &Theme, cx: &Context<Self>) -> Div {
        let row = div().pb_8();
        if let Some((composer, _)) = &own_box.open {
            return row.child(self.own_box_size.view(composer.clone()));
        }
        row.child(
            self.own_box_size.view(
                reachable(div().id("add-comment"), theme.text)
                    .flex()
                    .gap_3()
                    .cursor_text()
                    .when(!hides(Part::CommentPictures, cx), |row| {
                        let photo = own_box.avatar.clone().filter(|_| !covers(Cover::Account, cx));
                        row.child(picture(photo, 24.0, theme))
                    })
                    .child(
                        div()
                            .flex_1()
                            .h(px(25.0))
                            .mr_4()
                            .border_b_1()
                            .border_color(underline(theme))
                            .text_size(px(14.0))
                            .line_height(px(20.0))
                            .text_color(theme.text_secondary)
                            .child(word(Word::AddComment, cx)),
                    )
                    .on_click(cx.listener(Self::start_comment)),
            ),
        )
    }

    fn render_header(&self, theme: &Theme, cx: &Context<Self>) -> Div {
        let bounds = self.order_button.clone();
        div()
            .flex()
            .items_center()
            .gap_8()
            .mb_6()
            .child(div().text_size(px(20.0)).line_height(px(28.0)).headline().child(
                self.pages.title.clone().filter(|_| !hides_counts(cx)).unwrap_or_else(|| word(Word::Comments, cx)),
            ))
            .when(!self.pages.orders.is_empty() && !hides(Part::CommentOrder, cx), |header| {
                header.child(
                    div()
                        .relative()
                        .child(
                            reachable(div().id("comment-order"), theme.text)
                                .relative()
                                .rounded(px(4.0))
                                .flex()
                                .items_center()
                                .gap_2()
                                .cursor_pointer()
                                .text_size(px(14.0))
                                .font_weight(STRONG)
                                .child(Icon::Sort.view(24.0, theme.text))
                                .child(word(Word::SortBy, cx))
                                .child(
                                    canvas(move |area, _, _| bounds.set(area), |_, (), _, _| {}).absolute().inset_0(),
                                )
                                .on_click(cx.listener(|this, _, window, cx| this.open_order_menu(window, cx))),
                        )
                        .child(self.order_menu.clone()),
                )
            })
    }

    fn open_order_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The click that closes the menu can be on its button.
        if self.order_menu.read(cx).is_shown() {
            return;
        }
        let entry = |(index, order): (usize, &CommentOrder)| {
            let this = cx.weak_entity();
            let choose = move |_: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |this, cx| this.choose_order(index, cx));
            };
            MenuEntry::choice(order.name.clone(), order.is_current, choose).with_detail(order.description.clone())
        };
        let entries = self.pages.orders.iter().enumerate().map(entry).collect();
        let position = self.order_button.get().bottom_left() + point(px(0.0), px(8.0));
        self.order_menu.update(cx, |menu, cx| menu.open(position, entries, window, cx));
    }

    fn render_message(&self, theme: &Theme, cx: &Context<Self>) -> Option<Div> {
        let message = self.pages.message(self.threads.read(cx).is_empty())?;
        let retry = self.pages.has_failed.then(|| {
            div()
                .id("retry-comments")
                .h(px(36.0))
                .px_4()
                .flex()
                .items_center()
                .rounded_full()
                .cursor_pointer()
                .bg(theme.chip)
                .hover(|style| style.bg(theme.chip_hover))
                .text_color(theme.text)
                .font_weight(FontWeight::MEDIUM)
                .child("Try again")
                .on_click(cx.listener(|this, _, _, cx| this.load_more(cx)))
        });
        let message = div()
            .flex()
            .flex_col()
            .items_center()
            .gap_3()
            .py_6()
            .text_size(px(14.0))
            .line_height(px(20.0))
            .text_color(theme.text_secondary)
            .child(message)
            .children(retry);
        Some(message)
    }

    // Loads the next page once it's within a screen of the visible part of the page.
    fn render_end(&self, theme: &Theme, cx: &Context<Self>) -> Div {
        let end = div().h(px(72.0)).flex().items_center().justify_center();
        if self.load.is_some() {
            return end.child(spinner("comments-spinner", 32.0, theme));
        }
        let this = cx.weak_entity();
        end.child(canvas(
            move |bounds, window, cx| {
                let visible = window.content_mask().bounds;
                if bounds.top() < visible.bottom() + visible.size.height {
                    window.defer(cx, move |_, cx| {
                        let _ = this.update(cx, |this, cx| this.load_more(cx));
                    });
                }
            },
            |_, _, _, _| {},
        ))
    }
}

impl Render for CommentsView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let height = self.threads.update(cx, |threads, _| (!threads.is_empty()).then(|| threads.step()));
        let threads = height.map(|height| {
            // The page redraws for the player's clock. A cached view is only rebuilt when it changes or scrolls.
            self.threads.clone().cached(StyleRefinement::default().w_full().h(height))
        });
        let theme = cx.global::<Theme>();
        let has_more = self.pages.has_more();
        div()
            .flex()
            .flex_col()
            .pt_6()
            .when(self.pages.is_loaded, |comments| comments.child(self.render_header(theme, cx)))
            .children(self.own_box.as_ref().map(|own_box| self.render_own_box(own_box, theme, cx)))
            .children(threads)
            .children(self.render_message(theme, cx))
            .when(has_more, |comments| comments.child(self.render_end(theme, cx)))
            .child(self.popup.clone())
    }
}
