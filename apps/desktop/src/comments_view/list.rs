use std::mem::take;
use std::rc::Rc;

use anyhow::Result;
use ferristube_backend::{Translation, Word, word};
use ferristube_innertube::{
    Comment, CommentAnswer, CommentSource, Comments, DeleteAction, EditFailure, EditedComment, LikeStatus, Target,
};
use ferristube_tidy::Parts;
use gpui::prelude::*;
use gpui::{
    AnyElement, App, AvailableSpace, Bounds, ContentMask, Context, Entity, EventEmitter, Focusable, MouseButton,
    MouseDownEvent, Pixels, Point, SharedString, Subscription, TextRow, Window, canvas, div, point, px, size,
};
use log::Level;

use super::CommentsEvent;
use super::branches::{button_left, text_left};
use super::composer::{Composer, ComposerEvent, EmojiShelf, Purpose};
use super::entry::{Entry, Handlers, Press};
use super::find::comment_spot;
use super::parts::{STRONG, spinner};
use super::popup::{Choice, Content, Popup};
use super::thread::{CommentItem, Item, Keys, Kind, OpenBox, Row, Thread};
use crate::backend::{Backend, unless_offline};
use crate::cards::hides_counts;
use crate::context_menu::ContextMenu;
use crate::extensions::Extensions;
use crate::form::reachable;
use crate::icons::Icon;
use crate::rich_text::link_menu;
use crate::streamer::Streamer;
use crate::theme::Theme;

// Comments this close to the visible part of the page are drawn too, so their pictures are ready.
const AHEAD: f32 = 300.0;
// The part next to the outermost line that takes clicks for it.
const LINE_AREA: f32 = 36.0;

pub struct ThreadList {
    backend: Backend,
    popup: Entity<Popup>,
    pub(super) threads: Vec<Thread>,
    // Where the first one began in the last frame.
    pub(super) top: Pixels,
    keys: Keys,
    // Comments from here, which later pages bring again.
    posted: Vec<String>,
    handlers: Handlers,
    // The person's own picture.
    pub avatar: Option<SharedString>,
    pub emojis: Rc<EmojiShelf>,
    pub source: CommentSource,
    // The thread and the row whose line the mouse is on.
    lit: Option<(u64, Row)>,
    // Says where the first comment is, once.
    pub reveals_first: bool,
    // As this frame is laid out.
    height: Pixels,
    hidden: Parts,
    _extensions: Subscription,
}

// A row at its place, and the part of it that shows.
type Placed = (AnyElement, Option<ContentMask<Pixels>>);

impl EventEmitter<CommentsEvent> for ThreadList {}

impl ThreadList {
    pub fn new(popup: Entity<Popup>, cx: &mut Context<Self>) -> Self {
        let (opened, pressed, right_clicked) = (cx.weak_entity(), cx.weak_entity(), cx.weak_entity());
        Self {
            backend: cx.global::<Backend>().clone(),
            popup,
            threads: Vec::new(),
            top: px(0.0),
            keys: Keys::default(),
            posted: Vec::new(),
            handlers: Handlers {
                open: Rc::new(move |target: &Target, _: &mut Window, cx: &mut App| {
                    let _ = opened.update(cx, |_, cx| cx.emit(CommentsEvent::Open(target.clone())));
                }),
                menu: Rc::new(move |target: &Target, position: Point<Pixels>, _: &mut Window, cx: &mut App| {
                    let menu = link_menu(target, position);
                    let _ = right_clicked.update(cx, |_, cx| cx.emit(CommentsEvent::Menu(menu)));
                }),
                press: Rc::new(move |key, press, position, window: &mut Window, cx: &mut App| {
                    let _ = pressed.update(cx, |this, cx| this.press(key, press, position, window, cx));
                }),
            },
            avatar: None,
            emojis: Rc::default(),
            source: CommentSource::Video,
            lit: None,
            reveals_first: false,
            height: px(0.0),
            hidden: cx.global::<Extensions>().tidy().parts(),
            _extensions: cx.observe_global::<Extensions>(|this, cx| {
                let hidden = cx.global::<Extensions>().tidy().parts();
                if this.hidden != hidden {
                    this.hidden = hidden;
                    this.threads.iter_mut().for_each(|thread| thread.set_hidden(hidden));
                }
                cx.notify();
            }),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.threads.is_empty()
    }

    pub fn has_draft(&self, cx: &App) -> bool {
        let boxes = self.threads.iter().flat_map(Thread::comments).flat_map(|comment| [&comment.reply, &comment.edit]);
        boxes.flatten().any(|open| open.composer.read(cx).has_draft(cx))
    }

    // Replies that are still loading for the old comments are dropped with them.
    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.threads.clear();
        self.posted.clear();
        self.lit = None;
        cx.notify();
    }

    pub fn extend(&mut self, comments: Vec<Comment>, cx: &mut Context<Self>) {
        for comment in comments {
            if !self.posted.contains(&comment.id) {
                self.threads.push(Thread::new(comment, self.hidden, &mut self.keys));
            }
        }
        cx.notify();
    }

    pub fn put_first(&mut self, comment: Comment, cx: &mut Context<Self>) {
        self.posted.push(comment.id.clone());
        let mut thread = Thread::new(comment, self.hidden, &mut self.keys);
        if let Some(comment) = thread.item_mut(0).and_then(Item::comment_mut) {
            comment.entry.appear(cx);
        }
        self.threads.insert(0, thread);
        cx.notify();
    }

    // Moves on to the next frame, and returns how tall it is.
    pub fn step(&mut self) -> Pixels {
        self.threads.iter_mut().for_each(Thread::step);
        self.height = self.total_height();
        self.height
    }

    fn total_height(&self) -> Pixels {
        self.threads.iter().map(Thread::total_height).sum()
    }

    // Puts the rows near the visible part of the page at their exact place. Rows above it keep the height they were
    // measured at, and rows below it only count with a guess until they come closer.
    fn place(&mut self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) -> Vec<Placed> {
        let visible = window.content_mask().bounds;
        let (top, bottom) = (visible.top() - px(AHEAD), visible.bottom() + px(AHEAD));
        let width = bounds.size.width;
        let is_signed_in = self.backend.youtube.account().is_signed_in();
        let mut placed = Vec::new();
        let mut y = bounds.top();
        self.top = y;
        let list = cx.entity_id().as_u64();
        window.insert_text_rows(list);
        if !self.threads.is_empty() && take(&mut self.reveals_first) {
            cx.emit(CommentsEvent::Reveal(bounds.top()));
        }
        for index in 0..self.threads.len() {
            let mut next = Some(self.threads[index].first());
            let mut replies = None;
            let mut place = (index as u64) << 32;
            while let Some(row) = next {
                let thread = &self.threads[index];
                next = thread.after(row);
                let height = thread.height(row);
                if let Some(fold) = thread.fold().filter(|_| replies.is_none() && row.is_below()) {
                    replies = Some(Bounds::new(point(bounds.left(), y), size(width, fold)));
                }
                let is_out = y > bottom || (y + height < top && thread.is_measured(row, width));
                // A box still gets what someone types after it has scrolled away.
                let text_row = TextRow { list, index: place };
                place += 1;
                if is_out && !thread.has_focus(row, window, cx) && !window.wants_text_row(text_row) {
                    self.threads[index].settle(row);
                    y += height;
                    continue;
                }
                let is_leaving = thread.is_leaving(row);
                if is_leaving && thread.has_focus(row, window, cx) {
                    window.defer(cx, |window, cx| window.blur(cx));
                }
                let (mut element, natural) = self.lay_out(index, row, is_signed_in, width, window, cx);
                let at = point(bounds.left(), y);
                let height = self.threads[index].height(row);
                let own = (height != natural).then(|| Bounds::new(at, size(width, height)));
                let part = match (own, replies) {
                    (Some(own), Some(replies)) => Some(own.intersect(&replies)),
                    (own, replies) => own.or(replies),
                };
                let part = part.map(|bounds| ContentMask { bounds });
                // Nothing under an empty mask can be hit.
                let within_reach = if is_leaving { Some(ContentMask::default()) } else { part };
                window.with_text_row(text_row, |window| {
                    window.with_content_mask(within_reach, |window| element.prepaint_at(at, window, cx));
                });
                placed.push((element, part));
                y += height;
            }
            let thread = &mut self.threads[index];
            thread.aim();
            y = replies.map_or(y, |replies| replies.bottom()) + thread.gap();
        }
        // This frame was laid out with the old height, so what follows the comments is only right in the next one.
        if self.total_height() != self.height || self.threads.iter().any(Thread::is_moving) {
            cx.on_next_frame(window, |_, _, cx| cx.notify());
        }
        placed
    }

    fn lay_out(
        &mut self,
        index: usize,
        row: Row,
        is_signed_in: bool,
        width: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (AnyElement, Pixels) {
        let space = |width| size(AvailableSpace::Definite(width), AvailableSpace::MinContent);
        let thread = &mut self.threads[index];
        if let Row::Comment(item) = row
            && let Some(comment) = thread.item_mut(item).and_then(Item::comment_mut)
        {
            let streamer = cx.global::<Streamer>();
            comment.entry.disguise(streamer.revision(), streamer.hidden().map(|me| &**me));
        }
        if let Row::Comment(item) = row
            && let Some(entry) = thread.item_mut(item).and_then(|item| item.comment_mut()).map(|it| &mut it.entry)
            && !entry.is_measured(width)
        {
            let width = entry.text_width(width);
            let mut text = entry.measured_text(&self.handlers.open).w(width).into_any_element();
            entry.set_text_height(text.layout_as_root(space(width), window, cx).height);
        }

        let thread = &self.threads[index];
        let content = match row {
            Row::Comment(item) => self.render_comment(thread, item, is_signed_in, cx),
            Row::Reply(item) => {
                let reply = thread.item(item).and_then(|item| item.comment()?.reply.as_ref());
                let left = px(text_left(thread.level(row), thread.has_pictures()));
                div().pl(left).children(reply.map(|reply| reply.composer.clone())).into_any_element()
            }
            Row::More(_) | Row::Show | Row::Hide => self.render_button(thread, row, cx),
        };
        let branches = thread.branches(row);
        let key = thread.key();
        let is_lit = self.lit.is_some_and(|(thread, _)| thread == key);
        let element = div()
            .relative()
            .w_full()
            .pt(px(thread.top(row)))
            .children(branches.render(is_lit, cx.global::<Theme>()))
            .child(content)
            .when(thread.is_open && branches.has_first(), |element| {
                element.child(
                    div()
                        .id("thread-line")
                        .absolute()
                        .left_0()
                        .w(px(LINE_AREA))
                        .top(px(branches.avatar.filter(|(level, _)| *level == 0).map_or(0.0, |(_, bottom)| bottom)))
                        .bottom_0()
                        .cursor_pointer()
                        .on_hover(cx.listener(move |this, is_over, _, cx| {
                            if *is_over {
                                this.lit = Some((key, row));
                            } else if this.lit == Some((key, row)) {
                                this.lit = None;
                            }
                            cx.notify();
                        }))
                        .on_click(cx.listener(move |this, _, _, cx| this.toggle_replies(key, cx))),
                )
            });
        let id = match row {
            Row::Comment(item) | Row::More(item) => thread.item(item).map_or(0, |item| item.key * 2),
            Row::Reply(item) => thread.item(item).map_or(0, |item| item.key * 2 + 1),
            Row::Show | Row::Hide => key * 2 + 1,
        };
        let shown = thread.shown(row);
        let element = element.when(shown < 1.0, |element| element.opacity(shown));
        let mut element = element.id(("row", id)).into_any_element();
        let height = element.layout_as_root(space(width), window, cx).height;
        if let Some(comment) = match row {
            Row::Comment(item) | Row::Reply(item) => {
                self.threads[index].item_mut(item).and_then(|item| item.comment_mut())
            }
            _ => None,
        } {
            match (row, &mut comment.reply) {
                (Row::Reply(_), Some(reply)) => reply.set_height(height),
                _ => comment.entry.set_height(height, width),
            }
        }
        (element, height)
    }

    fn render_comment(&self, thread: &Thread, item: usize, is_signed_in: bool, cx: &Context<Self>) -> AnyElement {
        let Some((key, comment)) = thread.item(item).and_then(|item| Some((item.key, item.comment()?))) else {
            return div().into_any_element();
        };
        let (text, report) = (comment.entry.text(), comment.entry.actions.report.clone());
        let editor = comment.edit.as_ref().map(|edit| edit.composer.clone());
        let is_edited = editor.is_some();
        comment
            .entry
            .render(key, &self.handlers, is_signed_in, editor, cx)
            .text_spot(comment_spot(key))
            .when(!is_edited, |row| {
                row.on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |_, event: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        let menu = ContextMenu::text(event.position, text.to_string());
                        cx.emit(CommentsEvent::Menu(menu.with_report(report.clone())));
                    }),
                )
            })
            .into_any_element()
    }

    fn render_button(&self, thread: &Thread, row: Row, cx: &Context<Self>) -> AnyElement {
        let theme = cx.global::<Theme>();
        let key = thread.key();
        let line = div().w_full().h(px(40.0)).pl(px(button_left(thread.level(row)))).flex();
        let more = match row {
            Row::More(item) => thread.item(item).and_then(|item| match &item.kind {
                Kind::More { load, .. } => Some((item.key, load.is_some())),
                Kind::Comment(_) => None,
            }),
            _ => None,
        };
        if let Some((more, true)) = more {
            let spinner = spinner(("replies-spinner", more), 24.0, theme);
            return line.child(div().px_4().py_2().child(spinner)).into_any_element();
        }
        let (label, icon) = match row {
            Row::Show if hides_counts(cx) => (word(Word::ViewReplies, cx), Icon::ExpandMore),
            Row::Show => (thread.label(cx), Icon::ExpandMore),
            Row::Hide => ("Hide replies".into(), Icon::ExpandLess),
            _ => (word(Word::MoreReplies, cx), Icon::ExpandMore),
        };
        let hover = theme.chip_hover;
        let button = reachable(div().id("replies"), theme.text)
            .h(px(40.0))
            .px_4()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.0))
            .rounded_full()
            .cursor_pointer()
            .hover(move |style| style.bg(hover))
            .text_size(px(14.0))
            .font_weight(STRONG)
            .child(label)
            .child(icon.view(24.0, theme.text))
            .on_click(cx.listener(move |this, _, _, cx| match more {
                Some((more, _)) => this.load_replies(more, cx),
                None => this.toggle_replies(key, cx),
            }));
        line.child(button).into_any_element()
    }

    pub(super) fn find(&self, key: u64) -> Option<(usize, usize)> {
        self.threads.iter().enumerate().find_map(|(index, thread)| Some((index, thread.find(key)?)))
    }

    fn comment_mut(&mut self, key: u64) -> Option<&mut CommentItem> {
        let (thread, item) = self.find(key)?;
        self.threads[thread].item_mut(item)?.comment_mut()
    }

    fn entry_mut(&mut self, key: u64) -> Option<&mut Entry> {
        Some(&mut self.comment_mut(key)?.entry)
    }

    fn press(&mut self, key: u64, press: Press, position: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let is_signed_in = self.backend.youtube.account().is_signed_in();
        match press {
            Press::Expand => {
                if let Some(entry) = self.entry_mut(key) {
                    entry.toggle(cx);
                    cx.notify();
                }
            }
            Press::Translate => self.translate(key, cx),
            Press::Like | Press::Dislike | Press::Reply if !is_signed_in => {
                self.ask(
                    Content::SignIn,
                    position + cx.direction().distance(point(px(-24.0), px(20.0))),
                    key,
                    window,
                    cx,
                );
            }
            Press::Like => self.rate(key, LikeStatus::Liked, cx),
            Press::Dislike => self.rate(key, LikeStatus::Disliked, cx),
            Press::Reply => self.start_reply(key, window, cx),
            Press::More => {
                let Some(entry) = self.entry_mut(key) else { return };
                let (can_edit, can_delete) = (entry.actions.edit.is_some(), entry.actions.delete.is_some());
                if can_edit || can_delete {
                    self.ask(Content::Menu { can_edit, can_delete }, position, key, window, cx);
                } else {
                    let menu = ContextMenu::text(position, entry.text().to_string());
                    cx.emit(CommentsEvent::Menu(menu.with_report(entry.actions.report.clone())));
                }
            }
        }
    }

    fn translate(&mut self, key: u64, cx: &mut Context<Self>) {
        let Some(entry) = self.entry_mut(key) else { return };
        entry.glide(cx);
        let offer = entry.translation.as_mut().and_then(Translation::toggle);
        entry.retell();
        cx.notify();
        let Some(offer) = offer else { return };
        let youtube = self.backend.youtube.clone();
        let text = self.backend.run(async move { youtube.translate(&offer).await });
        cx.spawn(async move |this, cx| {
            let text = text.await;
            let _ = this.update(cx, |this, cx| {
                let Some(entry) = this.entry_mut(key) else { return };
                entry.glide(cx);
                let is_there = entry.translation.as_mut().is_some_and(|translation| translation.receive(text));
                entry.retell();
                if !is_there {
                    cx.emit(CommentsEvent::Notice("The comment wasn't translated. Try again.".into()));
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn ask(
        &mut self,
        content: Content,
        position: Point<Pixels>,
        key: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let this = cx.weak_entity();
        let on_choice = move |choice, window: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| this.choose(key, choice, window, cx));
        };
        self.popup.update(cx, |popup, cx| popup.open(content, position, on_choice, window, cx));
    }

    fn choose(&mut self, key: u64, choice: Choice, window: &mut Window, cx: &mut Context<Self>) {
        match choice {
            Choice::SignIn => cx.emit(CommentsEvent::SignIn),
            Choice::Edit => self.start_edit(key, window, cx),
            Choice::AskToDelete => {
                let Some(delete) = self.entry_mut(key).and_then(|entry| entry.actions.delete.as_ref()) else { return };
                let title = delete.title.clone().unwrap_or_else(|| "Delete comment".into()).into();
                let message =
                    delete.message.clone().unwrap_or_else(|| "Delete your comment permanently?".into()).into();
                self.ask(Content::Delete { title, message }, Point::default(), key, window, cx);
            }
            Choice::Delete => self.delete(key, cx),
        }
    }

    // Shows the change at once and takes it back if YouTube refuses it.
    fn rate(&mut self, key: u64, wanted: LikeStatus, cx: &mut Context<Self>) {
        let backend = self.backend.clone();
        let Some(who) = backend.youtube.account().identity() else { return };
        let Some(entry) = self.entry_mut(key).filter(|entry| !entry.is_busy) else { return };
        let before = entry.rating;
        let is_undone = before == wanted;
        let action = match (wanted, is_undone) {
            (LikeStatus::Liked, false) => &entry.actions.like,
            (LikeStatus::Liked, true) => &entry.actions.unlike,
            (_, false) => &entry.actions.dislike,
            (_, true) => &entry.actions.undislike,
        };
        let Some(action) = action.clone() else { return };
        entry.rating = if is_undone { LikeStatus::None } else { wanted };
        if entry.rating == LikeStatus::Liked {
            entry.pop.start();
        }
        entry.is_busy = true;
        let sent = backend.run({
            let youtube = backend.youtube.clone();
            async move { Ok(youtube.act_on_comment(&who, &action).await) }
        });
        cx.spawn(async move |this, cx| {
            let answer = sent.await.unwrap_or_else(|error| Err(EditFailure::Unclear(error)));
            let _ = this.update(cx, |this, cx| {
                let Some(entry) = this.entry_mut(key) else { return };
                entry.is_busy = false;
                if let Err(notice) = done(answer, "Your vote wasn't saved. Try again.", "your vote was saved") {
                    entry.rating = before;
                    cx.emit(CommentsEvent::Notice(notice));
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn delete(&mut self, key: u64, cx: &mut Context<Self>) {
        let backend = self.backend.clone();
        let Some(who) = backend.youtube.account().identity() else { return };
        let Some(entry) = self.entry_mut(key).filter(|entry| !entry.is_busy) else { return };
        let Some(DeleteAction { action, .. }) = entry.actions.delete.clone() else { return };
        entry.is_busy = true;
        let sent = backend.run({
            let youtube = backend.youtube.clone();
            async move { Ok(youtube.act_on_comment(&who, &action).await) }
        });
        cx.spawn(async move |this, cx| {
            let answer = sent.await.unwrap_or_else(|error| Err(EditFailure::Unclear(error)));
            let _ = this.update(cx, |this, cx| {
                let Some((thread, item)) = this.find(key) else { return };
                match done(answer, "Your comment wasn't deleted. Try again.", "your comment was deleted") {
                    Ok(()) if item == 0 => {
                        this.threads.remove(thread);
                    }
                    Ok(()) => this.threads[thread].remove(item),
                    Err(notice) => {
                        if let Some(entry) = this.entry_mut(key) {
                            entry.is_busy = false;
                        }
                        cx.emit(CommentsEvent::Notice(notice));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn open_box(
        &self,
        key: u64,
        purpose: Purpose,
        text: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> OpenBox {
        let (avatar, emojis) = (self.avatar.clone(), self.emojis.clone());
        let composer = cx.new(|cx| Composer::new(purpose, text, avatar, emojis, cx));
        window.focus(&composer.focus_handle(cx), cx);
        let events = cx.subscribe(&composer, move |this, _, event, cx| match event {
            ComposerEvent::Cancel => this.close_box(key, purpose, cx),
            ComposerEvent::Send(text) if purpose == Purpose::Edit => this.send_edit(key, text.clone(), cx),
            ComposerEvent::Send(text) => this.send_reply(key, text.clone(), cx),
        });
        OpenBox::new(composer, events)
    }

    fn close_box(&mut self, key: u64, purpose: Purpose, cx: &mut Context<Self>) {
        if let Some(comment) = self.comment_mut(key) {
            match purpose {
                Purpose::Edit => {
                    comment.entry.glide(cx);
                    comment.edit = None;
                }
                _ => {
                    if let Some(reply) = &mut comment.reply {
                        reply.leave(cx);
                    }
                }
            }
            cx.notify();
        }
    }

    // Keeps what was typed, so it can be sent again.
    fn fail(&mut self, key: u64, purpose: Purpose, notice: SharedString, cx: &mut Context<Self>) {
        let open = self.comment_mut(key).and_then(|comment| match purpose {
            Purpose::Edit => comment.edit.as_ref(),
            _ => comment.reply.as_ref(),
        });
        if let Some(open) = open {
            open.composer.clone().update(cx, Composer::has_failed);
        }
        cx.emit(CommentsEvent::Notice(notice));
    }

    fn start_reply(&mut self, key: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some((thread, item)) = self.find(key) else { return };
        let Some(item) = self.threads[thread].item(item) else { return };
        let Some(comment) = item.comment() else { return };
        if let Some(reply) = &comment.reply {
            let is_leaving = reply.is_leaving;
            window.focus(&reply.composer.focus_handle(cx), cx);
            if is_leaving && let Some(reply) = self.comment_mut(key).and_then(|comment| comment.reply.as_mut()) {
                reply.appear(cx);
                cx.notify();
            }
            return;
        }
        let Some(action) = &comment.entry.actions.reply else { return };
        let name = || (item.level > 0).then(|| format!("{} ", comment.entry.author));
        let text = action.text.clone().or_else(name).unwrap_or_default();
        // Someone who answers themselves would have their name in the box.
        let shows_me = cx.global::<Streamer>().hidden().is_some_and(|me| me.is_in(&text));
        let text = if shows_me { String::new() } else { text };
        let mut reply = self.open_box(key, Purpose::Reply, text, window, cx);
        reply.appear(cx);
        if let Some(comment) = self.comment_mut(key) {
            comment.reply = Some(reply);
        }
        cx.notify();
    }

    fn start_edit(&mut self, key: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(entry) = self.entry_mut(key) else { return };
        let Some(action) = &entry.actions.edit else { return };
        let text = action.text.clone().unwrap_or_else(|| entry.text().to_string());
        let edit = self.open_box(key, Purpose::Edit, text, window, cx);
        if let Some(comment) = self.comment_mut(key) {
            comment.entry.glide(cx);
            comment.edit = Some(edit);
        }
        cx.notify();
    }

    fn send_reply(&mut self, key: u64, text: String, cx: &mut Context<Self>) {
        let backend = self.backend.clone();
        let Some(who) = backend.youtube.account().identity() else { return };
        let Some(action) = self.entry_mut(key).and_then(|entry| entry.actions.reply.clone()) else { return };
        let sent = backend.run({
            let youtube = backend.youtube.clone();
            async move { Ok(youtube.post_reply(&who, &action, &text).await) }
        });
        cx.spawn(async move |this, cx| {
            let answer = sent.await.unwrap_or_else(|error| Err(EditFailure::Unclear(error)));
            let _ = this.update(cx, |this, cx| match Purpose::Reply.outcome(answer) {
                Ok(reply) => {
                    this.close_box(key, Purpose::Reply, cx);
                    match (reply, this.find(key)) {
                        (Some(reply), Some((thread, item))) => {
                            this.posted.push(reply.id.clone());
                            this.threads[thread].add_reply(item, reply, &mut this.keys, cx);
                        }
                        _ => cx.emit(CommentsEvent::Notice("Your reply was posted.".into())),
                    }
                    cx.notify();
                }
                Err(notice) => this.fail(key, Purpose::Reply, notice, cx),
            });
        })
        .detach();
    }

    fn send_edit(&mut self, key: u64, text: String, cx: &mut Context<Self>) {
        let backend = self.backend.clone();
        let Some(who) = backend.youtube.account().identity() else { return };
        let Some(action) = self.entry_mut(key).and_then(|entry| entry.actions.edit.clone()) else { return };
        let sent = backend.run({
            let (youtube, text) = (backend.youtube.clone(), text.clone());
            async move { Ok(youtube.edit_comment(&who, &action, &text).await) }
        });
        cx.spawn(async move |this, cx| {
            let answer = sent.await.unwrap_or_else(|error| Err(EditFailure::Unclear(error)));
            let _ = this.update(cx, |this, cx| match Purpose::Edit.outcome(answer) {
                Ok(edited) => {
                    let emojis = this.emojis.clone();
                    if let Some(entry) = this.entry_mut(key) {
                        if let Some(action) = &mut entry.actions.edit {
                            action.text = Some(text.clone());
                        }
                        let typed = || EditedComment { content: emojis.typed(text), published: None };
                        entry.change(edited.unwrap_or_else(typed));
                    }
                    this.close_box(key, Purpose::Edit, cx);
                }
                Err(notice) => this.fail(key, Purpose::Edit, notice, cx),
            });
        })
        .detach();
    }

    fn toggle_replies(&mut self, key: u64, cx: &mut Context<Self>) {
        let Some(thread) = self.threads.iter_mut().find(|thread| thread.key() == key) else { return };
        thread.glide(cx);
        thread.is_open = !thread.is_open;
        self.lit = None;
        if let Some(more) = thread.first_load().filter(|_| thread.is_open) {
            self.load_replies(more, cx);
        }
        cx.notify();
    }

    fn load_replies(&mut self, key: u64, cx: &mut Context<Self>) {
        let (backend, source) = (self.backend.clone(), self.source);
        let Some((thread, item)) = self.find(key) else { return };
        let Some(item) = self.threads[thread].item_mut(item) else { return };
        let Kind::More { token, load } = &mut item.kind else { return };
        if load.is_some() {
            return;
        }
        let page = backend.run({
            let (youtube, token) = (backend.youtube.clone(), token.clone());
            async move { youtube.comments(source, &token).await }
        });
        *load = Some(cx.spawn(async move |this, cx| {
            let page = page.await;
            let _ = this.update(cx, |this, cx| this.receive_replies(key, page, cx));
        }));
        cx.notify();
    }

    fn receive_replies(&mut self, key: u64, page: Result<Comments>, cx: &mut Context<Self>) {
        let Some((index, item)) = self.find(key) else { return };
        let thread = &mut self.threads[index];
        if thread.is_open {
            thread.glide(cx);
        }
        match page {
            Ok(mut page) => {
                // A page without replies that still points to another one would load forever.
                let next = page.next.filter(|_| !page.threads.is_empty());
                page.threads.retain(|reply| !self.posted.contains(&reply.id));
                thread.replace_more(item, page.threads, next, &mut self.keys);
            }
            Err(error) => {
                log::log!(unless_offline(&error, Level::Error), "replies didn't load: {error:#}");
                if let Some(Kind::More { load, .. }) = thread.item_mut(item).map(|item| &mut item.kind) {
                    *load = None;
                }
                thread.is_open &= thread.has_replies();
                cx.emit(CommentsEvent::Notice("Replies didn't load. Try again.".into()));
            }
        }
        cx.notify();
    }
}

// `unsure` ends "it's unclear whether".
fn done(answer: Result<CommentAnswer, EditFailure>, failed: &'static str, unsure: &str) -> Result<(), SharedString> {
    match answer {
        Ok(CommentAnswer::Done(())) => Ok(()),
        Ok(CommentAnswer::Refused(reason)) => Err(reason.map_or(failed.into(), SharedString::from)),
        Err(failure) => {
            log::warn!("a comment wasn't changed: {failure}");
            Err(match failure {
                EditFailure::Refused(_) => failed.into(),
                EditFailure::Unclear(_) => format!("YouTube didn't answer, so it's unclear whether {unsure}.").into(),
            })
        }
    }
}

impl Render for ThreadList {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity();
        canvas(
            move |bounds, window, cx| this.update(cx, |this, cx| this.place(bounds, window, cx)),
            |_, mut rows, window, cx| {
                for (row, part) in &mut rows {
                    window.with_content_mask(part.take(), |window| row.paint(window, cx));
                }
            },
        )
        .size_full()
    }
}
