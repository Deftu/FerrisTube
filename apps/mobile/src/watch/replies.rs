use ferristube_backend::{Word, unless_offline, word};
use ferristube_innertube::{Comment as Found, Comments as Page, Replies};
use ferristube_ui::theme::Theme;
use gpui::prelude::*;
use gpui::{AnyElement, Context, FontWeight, ListAlignment, ListState, Role, Task, div, px};
use log::Level;

use super::comment::Comment;
use super::comments::{Comments, CommentsEvent};
use crate::letters::Grows;

const OVERDRAW: f32 = 600.0;
const LEFT: f32 = 84.0;

// Where a comment is.
#[derive(Clone, Copy, Debug)]
pub enum Place {
    Comment(usize),
    Reply(usize),
}

// A comment with its replies below it, which take the place of the other comments.
pub struct OpenThread {
    pub comment: usize,
    items: Vec<Item>,
    // Its first line is the comment itself.
    pub list: ListState,
}

enum Item {
    Reply(Box<Comment>),
    // More replies that can be loaded here.
    More { token: String, load: Option<Task<()>> },
}

fn flatten(replies: Replies, items: &mut Vec<Item>) {
    for mut reply in replies.threads {
        let deeper: Option<Replies> = reply.replies.take();
        items.push(Item::Reply(Box::new(Comment::new(reply, 1))));
        if let Some(deeper) = deeper {
            flatten(deeper, items);
        }
    }
    items.extend(replies.next.map(|token| Item::More { token, load: None }));
}

impl OpenThread {
    pub fn reply(&self, index: usize) -> Option<&Comment> {
        match self.items.get(index)? {
            Item::Reply(reply) => Some(reply),
            Item::More { .. } => None,
        }
    }

    pub fn find(&self, id: &str) -> Option<usize> {
        self.items.iter().position(|item| matches!(item, Item::Reply(reply) if reply.id == id))
    }

    // Right below what it answers, or on top. Its first line is the comment itself.
    pub fn insert(&mut self, reply: Found, after: Option<usize>) {
        let at = after.map_or(0, |after| after + 1);
        self.items.insert(at, Item::Reply(Box::new(Comment::new(reply, 1))));
        self.list.splice(at + 1..at + 1, 1);
    }

    pub fn remove(&mut self, index: usize) {
        self.items.remove(index);
        self.list.splice(index + 1..index + 2, 0);
    }

    pub fn reply_mut(&mut self, index: usize) -> Option<&mut Comment> {
        match self.items.get_mut(index)? {
            Item::Reply(reply) => Some(reply),
            Item::More { .. } => None,
        }
    }
}

impl Comments {
    pub fn has_replies_open(&self) -> bool {
        self.thread.is_some()
    }

    pub(super) fn open_replies(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(comment) = self.comments.get(index) else { return };
        let mut items = Vec::new();
        if let Some(replies) = comment.replies.clone() {
            flatten(replies, &mut items);
        }
        let list = ListState::new(items.len() + 1, ListAlignment::Top, px(OVERDRAW));
        // Nobody has to ask for the first ones. The person's own can be there before them.
        let is_own = |item: &Item| matches!(item, Item::Reply(reply) if self.posted.contains(&reply.id));
        let own = items.iter().take_while(|item| is_own(item)).count();
        let is_first = matches!(items.get(own), Some(Item::More { .. }));
        self.thread = Some(OpenThread { comment: index, items, list });
        if is_first {
            self.load_replies(own, cx);
        }
        // The title of the panel is another one now.
        cx.emit(CommentsEvent::Changed);
        cx.notify();
    }

    // Returns whether there were any.
    pub fn close_replies(&mut self, cx: &mut Context<Self>) -> bool {
        let was_open = self.thread.take().is_some();
        cx.emit(CommentsEvent::Changed);
        cx.notify();
        was_open
    }

    fn load_replies(&mut self, index: usize, cx: &mut Context<Self>) {
        let backend = self.backend.clone();
        let Some(thread) = &mut self.thread else { return };
        let Some(Item::More { token, load }) = thread.items.get_mut(index) else { return };
        if load.is_some() {
            return;
        }
        let (youtube, source, asked) = (backend.youtube.clone(), self.source, token.clone());
        let page = backend.run(async move { youtube.comments(source, &asked).await });
        let token = token.clone();
        // It goes with the thread that it belongs to.
        *load = Some(cx.spawn(async move |this, cx| {
            let page = page.await;
            let _ = this.update(cx, |this, cx| {
                match page {
                    Ok(page) => this.receive_replies(&token, page),
                    Err(error) => {
                        log::log!(unless_offline(&error, Level::Error), "replies didn't load: {error:#}");
                        if let Some(Item::More { load, .. }) = this.more_mut(&token).map(|(_, item)| item) {
                            *load = None;
                        }
                        cx.emit(CommentsEvent::Say("Replies didn't load. Try again.".into()));
                    }
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn more_mut(&mut self, token: &str) -> Option<(usize, &mut Item)> {
        let items = &mut self.thread.as_mut()?.items;
        items.iter_mut().enumerate().find(|(_, item)| matches!(item, Item::More { token: known, .. } if known == token))
    }

    fn receive_replies(&mut self, token: &str, page: Page) {
        let Some((index, _)) = self.more_mut(token) else { return };
        let Some(thread) = &mut self.thread else { return };
        // A page without replies that still points to another one would load forever.
        let next = page.next.filter(|_| !page.threads.is_empty());
        let mut threads: Vec<Found> = page.threads;
        threads.retain(|reply| !self.posted.iter().any(|posted| *posted == reply.id));
        let mut items = Vec::new();
        flatten(Replies { threads, next }, &mut items);
        let count = items.len();
        thread.items.splice(index..=index, items);
        thread.list.splice(index + 1..index + 2, count);
    }

    pub(super) fn render_reply_line(&self, index: usize, cx: &Context<Self>) -> AnyElement {
        let Some(thread) = &self.thread else { return div().into_any_element() };
        let Some(index) = index.checked_sub(1) else { return self.render_comment(Place::Comment(thread.comment), cx) };
        let theme = cx.global::<Theme>();
        match thread.items.get(index) {
            Some(Item::Reply(_)) => self.render_comment(Place::Reply(index), cx),
            Some(Item::More { load, .. }) => {
                let label = if load.is_some() { "Loading...".into() } else { word(Word::MoreReplies, cx) };
                div()
                    .id(("more-replies", index))
                    .role(Role::Button)
                    .aria_label(label.clone())
                    .tall(48.0)
                    .pl(px(LEFT))
                    .flex()
                    .items_center()
                    .text_size(px(12.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme.text)
                    .on_click(cx.listener(move |this, _, _, cx| this.load_replies(index, cx)))
                    .child(label)
                    .into_any_element()
            }
            None => div().into_any_element(),
        }
    }
}
