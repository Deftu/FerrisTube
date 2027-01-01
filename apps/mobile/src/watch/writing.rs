use std::rc::Rc;

use ferristube_backend::{Word, word, word_or};
use ferristube_innertube::{DeleteAction, EditFailure};
use ferristube_ui::chat::ChatEmojis;
use ferristube_ui::icons::Icon;
use ferristube_ui::theme::Theme;
use gpui::prelude::*;
use gpui::{App, Context, Div, Entity, Pixels, Role, SharedString, Subscription, Window, div, px};

use super::comment::Comment;
use super::comments::{Comments, CommentsEvent};
use super::replies::Place;
use crate::account::Deed;
use crate::drafts::{DraftEvent, Drafts, Stage, Way, Writing};
use crate::letters::Grows;
use crate::press::Touchable;
use crate::rating::trouble;
use crate::report::report;
use crate::sheet::{Entry, Menu};
use crate::video_row::avatar;

const SIDE: f32 = 12.0;
const BOX: f32 = 36.0;
const FIELD_RADIUS: f32 = 8.0;
const ABOVE_FIELD: f32 = 7.0;
const AVATAR: f32 = 24.0;

// What the person writes, changes and deletes here.
impl Comments {
    pub(super) fn follow_drafts(cx: &mut Context<Self>) -> [Subscription; 2] {
        let drafts = Drafts::of(cx);
        [
            cx.observe(&drafts, |_, _, cx| cx.notify()),
            cx.subscribe(&drafts, |this, _: Entity<Drafts>, event: &DraftEvent, cx| this.on_draft(event, cx)),
        ]
    }

    // They can come from a page that was closed since then.
    fn on_draft(&mut self, event: &DraftEvent, cx: &mut Context<Self>) {
        match event {
            DraftEvent::Commented { about, comment: Some(comment) } if *about == self.about => {
                if self.find(&comment.id).is_some() {
                    return;
                }
                self.posted.push(comment.id.clone().into());
                self.comments.insert(0, Comment::new(comment.as_ref().clone(), 0));
                self.list.splice(1..1, 1);
                // What there is to say where there are none.
                self.list.remeasure_items(self.comments.len() + 1..self.comments.len() + 2);
                if let Some(thread) = &mut self.thread {
                    thread.comment += 1;
                }
                cx.emit(CommentsEvent::Changed);
            }
            DraftEvent::Replied { to, reply: Some(reply) } => {
                let Some(place) = self.find(to) else { return };
                self.posted.push(reply.id.clone().into());
                let reply = reply.as_ref().clone();
                // The one that all of them are below, and the one right above this reply.
                let (comment, after) = match (place, &self.thread) {
                    (Place::Comment(index), _) => (index, None),
                    (Place::Reply(index), Some(thread)) => (thread.comment, Some(index)),
                    (Place::Reply(_), None) => return,
                };
                if let Some(comment) = self.comments.get_mut(comment) {
                    comment.keep_reply(reply.clone());
                }
                self.count_reply(comment, true);
                match &mut self.thread {
                    Some(thread) if thread.comment == comment => thread.insert(reply, after),
                    // Somebody reads the replies to another one.
                    Some(_) => {}
                    None => self.open_replies(comment, cx),
                }
            }
            DraftEvent::Edited { comment, edited, text } => {
                let Some(place) = self.find(comment) else { return };
                if let Some(comment) = self.comment_mut(place) {
                    comment.change(edited.clone(), text.clone());
                }
                let above = self.thread.as_ref().map(|thread| thread.comment);
                if let Some(above) = above.and_then(|above| self.comments.get_mut(above)) {
                    above.change_reply(comment, edited, text);
                }
                self.remeasure(place);
                cx.emit(CommentsEvent::Changed);
            }
            _ => return,
        }
        cx.notify();
    }

    fn count_reply(&mut self, comment: usize, is_there: bool) {
        if let Some(comment) = self.comments.get_mut(comment) {
            comment.count_reply(is_there);
        }
        self.remeasure(Place::Comment(comment));
    }

    // The same for each comment here.
    fn emojis(&self) -> ChatEmojis {
        ChatEmojis::of_comments(self.own_box.as_ref().map_or(&[][..], |own_box| &own_box.emojis.groups[..]))
    }

    fn start_comment(&mut self, cx: &mut Context<Self>) {
        if !self.backend.youtube.account().is_signed_in() {
            return cx.emit(CommentsEvent::Needs(Deed::Comment));
        }
        let Some(params) = self.own_box.as_ref().and_then(|own_box| own_box.params.clone()) else { return };
        // YouTube lists the newest ones second.
        let newest = self.pages.orders.get(1).map(|order| (self.source, order.token().to_owned()));
        let writing = Writing {
            about: self.about.clone(),
            to: None,
            start: SharedString::default(),
            way: Way::Comment { params },
            check: newest,
            emojis: self.emojis(),
        };
        cx.emit(CommentsEvent::Write(Box::new(writing)));
    }

    pub(super) fn start_reply(&mut self, place: Place, cx: &mut Context<Self>) {
        if !self.backend.youtube.account().is_signed_in() {
            return cx.emit(CommentsEvent::Needs(Deed::Comment));
        }
        let (source, emojis) = (self.source, self.emojis());
        let Some(comment) = self.comment_mut(place) else { return };
        let Some(action) = comment.actions.reply.clone() else { return };
        // A reply to a reply says whom it's for.
        let name = || (comment.level > 0).then(|| format!("{} ", comment.author));
        let start = action.text.clone().or_else(name).unwrap_or_default().into();
        let replies = comment.replies.as_ref().and_then(|replies| replies.next.clone());
        let writing = Writing {
            about: comment.id.clone(),
            to: Some(comment.author.clone()),
            start,
            way: Way::Reply(action),
            check: replies.map(|token| (source, token)),
            emojis,
        };
        cx.emit(CommentsEvent::Write(Box::new(writing)));
    }

    // What can be done with one of the person's own, or against somebody else's.
    pub(super) fn offer(&mut self, place: Place, cx: &mut Context<Self>) {
        let emojis = self.emojis();
        let Some(comment) = self.comment_mut(place).filter(|comment| !comment.is_leaving) else { return };
        let mut entries = Vec::with_capacity(2);
        if let Some(action) = comment.actions.edit.clone() {
            let writing = Writing {
                about: comment.id.clone(),
                to: None,
                start: action.text.clone().map_or_else(|| comment.text(), Into::into),
                way: Way::Edit(action),
                check: None,
                emojis,
            };
            let this = cx.weak_entity();
            let edit = move |_: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |_, cx| cx.emit(CommentsEvent::Write(Box::new(writing.clone()))));
            };
            entries.push(Entry::new(Icon::Edit, "Edit", Rc::new(edit)));
        }
        if let Some(delete) = comment.actions.delete.clone() {
            let (this, id) = (cx.weak_entity(), comment.id.clone());
            let ask = move |_: &mut Window, cx: &mut App| {
                let (this, id, delete) = (this.clone(), id.clone(), delete.clone());
                // The sheet that was pressed is still busy, and the next one takes its place.
                cx.defer(move |cx| {
                    let _ = this.update(cx, |_, cx| Self::ask_to_delete(id, delete, cx));
                });
            };
            entries.push(Entry::new(Icon::Delete, "Delete", Rc::new(ask)));
        }
        if let Some(form) = comment.actions.report.clone() {
            let act = move |_: &mut Window, cx: &mut App| report(form.clone(), cx);
            entries.push(Entry::new(Icon::ReportHistory, word(Word::Report, cx), Rc::new(act)));
        }
        cx.emit(CommentsEvent::Menu(Menu { entries, ..Menu::default() }));
    }

    fn ask_to_delete(id: SharedString, delete: DeleteAction, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        let act = move |_: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| this.delete(&id, delete.action.clone(), cx));
        };
        let entries = vec![Entry::new(Icon::Delete, "Delete", Rc::new(act))];
        cx.emit(CommentsEvent::Menu(Menu { title: Some("Delete comment?".into()), entries, ..Menu::default() }));
    }

    fn delete(&mut self, id: &SharedString, action: String, cx: &mut Context<Self>) {
        let Some(who) = self.backend.youtube.account().identity() else { return };
        let comment = self.find(id).and_then(|place| self.comment_mut(place));
        let Some(comment) = comment.filter(|comment| !comment.is_leaving) else { return };
        comment.is_leaving = true;
        let (youtube, id) = (self.backend.youtube.clone(), id.clone());
        let sent = self.backend.run(async move { Ok(youtube.act_on_comment(&who, &action).await) });
        cx.spawn(async move |this, cx| {
            let answer = sent.await.unwrap_or_else(|error| Err(EditFailure::Unclear(error)));
            let trouble = trouble(answer, "Couldn't delete. Try again.");
            let _ = this.update(cx, |this, cx| {
                if let Some(place) = this.find(&id) {
                    match trouble {
                        None => this.remove(place),
                        Some(_) => {
                            if let Some(comment) = this.comment_mut(place) {
                                comment.is_leaving = false;
                            }
                        }
                    }
                }
                if let Some(trouble) = trouble {
                    cx.emit(CommentsEvent::Say(trouble));
                }
                cx.emit(CommentsEvent::Changed);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn remove(&mut self, place: Place) {
        match place {
            Place::Comment(index) => {
                self.comments.remove(index);
                self.list.splice(index + 1..index + 2, 0);
                match &mut self.thread {
                    Some(thread) if thread.comment == index => self.thread = None,
                    Some(thread) if thread.comment > index => thread.comment -= 1,
                    _ => {}
                }
            }
            Place::Reply(index) => {
                let Some(thread) = &mut self.thread else { return };
                let id = thread.reply(index).map(|reply| reply.id.clone());
                thread.remove(index);
                let comment = thread.comment;
                if let (Some(id), Some(comment)) = (id, self.comments.get_mut(comment)) {
                    comment.forget_reply(&id);
                }
                self.count_reply(comment, false);
            }
        }
    }

    // Where a comment is written, with what is left of the last try. It stays below the list.
    pub(super) fn render_box(&self, below: Pixels, theme: &Theme, cx: &Context<Self>) -> Option<Div> {
        let is_signed_in = self.backend.youtube.account().is_signed_in();
        let is_closed = is_signed_in && self.own_box.as_ref().is_some_and(|own_box| own_box.params.is_none());
        if self.pages.is_turned_off || is_closed {
            return None;
        }
        let draft = Drafts::of(cx).read(cx).of_comment(&self.about);
        let is_sending = matches!(draft, Some((_, Stage::Sending)));
        let (text, color) = match draft {
            Some((_, Stage::Sending)) => ("Sending...".into(), theme.text_secondary),
            Some((text, _)) => (text, theme.text),
            None => (word(Word::AddComment, cx), theme.text_secondary),
        };
        let picture = self.own_box.as_ref().and_then(|own_box| own_box.avatar.clone()).filter(|_| is_signed_in);
        let field = div()
            .id("write-comment")
            .role(Role::Button)
            .aria_label(word_or(Word::AddComment, "Add a comment", cx))
            .flex_1()
            .min_w_0()
            .tall(BOX)
            .px(px(SIDE))
            .flex()
            .items_center()
            .rounded(px(FIELD_RADIUS))
            .bg(theme.chip)
            .text_size(px(14.0))
            .text_color(color)
            .when(!is_sending, |row| row.ripples(theme).on_click(cx.listener(|this, _, _, cx| this.start_comment(cx))))
            .child(div().min_w_0().truncate().child(text));
        Some(
            div()
                .flex_none()
                .w_full()
                .px(px(SIDE))
                .pt(px(ABOVE_FIELD))
                .pb(px(ABOVE_FIELD) + below)
                .flex()
                .items_center()
                .gap(px(SIDE))
                .bg(theme.menu)
                .child(avatar(picture.map(Into::into), AVATAR, theme))
                .child(field),
        )
    }
}
