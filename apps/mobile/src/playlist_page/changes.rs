use std::mem::{replace, take};
use std::rc::Rc;

use ferristube_innertube::{DetailsChange, OrderChange, PlaylistEdit};
use gpui::{App, Context, SharedString, Window};

use super::{Header, PlaylistPage, Row};
use crate::account::Deed;
use crate::destination::PageEvent;
use crate::notice::Notice;
use crate::own_playlists::{Outcome, OwnPlaylists, PlaylistEvent, Request, Words};
use crate::rating::keep_playlist;

// The order that somebody made by hand is the first one in the menu.
const MANUAL: usize = 0;

pub const PLAYLIST: Words = Words { subject: "playlist", done: "changed", success: None };
const MOVED: Words = Words { subject: "video", done: "moved", success: None };

// A change that shows on the page already, until YouTube has answered.
pub struct Pending {
    id: u64,
    step: Step,
    undo: Undo,
}

impl Pending {
    pub fn forget(&mut self) {
        self.undo = Undo::Nothing;
    }
}

// What a change does to the page.
#[derive(Clone)]
pub enum Step {
    Remove(String),
    // Behind another video, or at the top.
    Move { set_id: String, after: Option<String> },
    Details(DetailsChange),
    // To the order with this index. Only a page that is loaded again shows it.
    Sort(usize),
    Reload,
    Delete,
}

enum Undo {
    Nothing,
    Insert { at: usize, row: Box<Row> },
    Move { from: usize, to: usize },
    Details(Box<Header>),
    Sort(Option<usize>),
}

impl PlaylistPage {
    pub(super) fn change(&mut self, step: Step, request: Request, words: Words, cx: &mut Context<Self>) {
        let Some(who) = self.who.clone() else { return };
        let playlist = self.id.clone();
        let id = OwnPlaylists::of(cx).update(cx, |all, cx| all.send(who, playlist, request, words, cx));
        self.note(id, step, cx);
    }

    fn note(&mut self, id: u64, step: Step, cx: &mut Context<Self>) {
        self.cancel_drag(cx);
        let undo = self.apply(&step, cx);
        self.pending.push(Pending { id, step, undo });
        cx.notify();
    }

    pub(super) fn on_playlist(&mut self, event: &PlaylistEvent, cx: &mut Context<Self>) {
        let PlaylistEvent::Answered { id, playlist, outcome } = event else { return };
        if *playlist != self.id {
            return;
        }
        let Some(place) = self.pending.iter().position(|change| change.id == *id) else {
            // Another page for the same playlist made it, or this one before it was loaded again.
            if *outcome == Outcome::Done && self.pending.is_empty() && !self.is_filtered() {
                self.reload(cx);
            }
            return;
        };
        // The list that is on its way can be from before this change.
        let is_outdated = *outcome == Outcome::Done && self.load.is_some() && self.next.is_none();
        match outcome {
            Outcome::Done => match self.pending.remove(place).step {
                Step::Sort(_) | Step::Reload => self.reload(cx),
                // A video that was put somewhere by hand leaves the playlist's own order.
                Step::Move { .. } => {
                    self.marked_order.get_or_insert(MANUAL);
                    if is_outdated {
                        self.reload(cx);
                    }
                }
                Step::Delete => cx.emit(PageEvent::Leave),
                Step::Remove(_) | Step::Details(_) if is_outdated => self.reload(cx),
                Step::Remove(_) | Step::Details(_) => {}
            },
            Outcome::Refused | Outcome::Unsent => self.undo_at(place, cx),
            Outcome::Unclear => {
                self.pending.clear();
                self.reload(cx);
            }
        }
        cx.notify();
    }

    // New rows don't have in them what YouTube hasn't heard of yet.
    pub(super) fn apply_pending(&mut self, cx: &mut Context<Self>) {
        let mut pending = take(&mut self.pending);
        for change in pending.iter_mut().filter(|change| matches!(change.undo, Undo::Nothing)) {
            change.undo = self.apply(&change.step, cx);
        }
        self.pending = pending;
    }

    // Takes one change back, below the later ones.
    fn undo_at(&mut self, place: usize, cx: &mut Context<Self>) {
        self.cancel_drag(cx);
        let mut later = self.pending.split_off(place);
        for change in later.iter_mut().rev() {
            let undo = replace(&mut change.undo, Undo::Nothing);
            self.undo(undo, cx);
        }
        later.remove(0);
        for change in &mut later {
            change.undo = self.apply(&change.step, cx);
        }
        self.pending.extend(later);
    }

    pub(super) fn is_leaving(&self) -> bool {
        self.pending.iter().any(|change| matches!(change.step, Step::Delete))
    }

    fn apply(&mut self, step: &Step, cx: &mut Context<Self>) -> Undo {
        match step {
            Step::Remove(set_id) => {
                let Some(at) = self.position(set_id) else { return Undo::Nothing };
                Undo::Insert { at, row: Box::new(self.take_row(at, cx)) }
            }
            Step::Move { set_id, after } => {
                let Some(from) = self.position(set_id) else { return Undo::Nothing };
                let to = match after {
                    None => 0,
                    Some(after) => match self.position(after) {
                        Some(after) if after < from => after + 1,
                        Some(after) => after,
                        None => return Undo::Nothing,
                    },
                };
                self.move_row(from, to, cx);
                Undo::Move { from, to }
            }
            Step::Details(change) => {
                let Some(header) = &mut self.header else { return Undo::Nothing };
                let old = Box::new(header.clone());
                header.change(change);
                self.list.remeasure_items(0..1);
                Undo::Details(old)
            }
            Step::Sort(order) => Undo::Sort(self.marked_order.replace(*order)),
            Step::Reload | Step::Delete => Undo::Nothing,
        }
    }

    fn undo(&mut self, undo: Undo, cx: &mut Context<Self>) {
        match undo {
            Undo::Nothing => {}
            Undo::Insert { at, row } => self.put_row(at.min(self.rows.len()), *row, cx),
            Undo::Move { from, to } if to < self.rows.len() && from < self.rows.len() => self.move_row(to, from, cx),
            Undo::Move { .. } => {}
            Undo::Details(old) => {
                self.header = Some(*old);
                self.count_again();
                self.list.remeasure_items(0..1);
            }
            Undo::Sort(order) => self.marked_order = order,
        }
    }

    pub(super) fn position(&self, set_id: &str) -> Option<usize> {
        self.rows.iter().position(|row| row.edits.set_id.as_deref() == Some(set_id))
    }

    pub(super) fn can_remove(&self, index: usize) -> bool {
        let can_remove = self.header.as_ref().is_some_and(|header| header.rights.can_remove);
        let row = self.rows.get(index).filter(|_| self.who.is_some());
        row.is_some_and(|row| row.edits.set_id.is_some() && (row.edits.remove.is_some() || can_remove))
    }

    // YouTube only hears of it once the button that takes it back is gone.
    pub(super) fn remove(&mut self, index: usize, cx: &mut Context<Self>) {
        let (Some(who), Some(row)) = (self.who.clone(), self.rows.get(index).filter(|_| self.can_remove(index))) else {
            return;
        };
        let Some(set_id) = row.edits.set_id.clone() else { return };
        let edit = row.edits.remove.as_ref().map(|remove| remove.edit.clone());
        let request = Request::Edit(edit.unwrap_or_else(|| PlaylistEdit::remove(&self.id, &set_id)));
        let (playlist, words) = (self.id.clone(), Words { subject: "video", done: "removed", success: None });
        let id = OwnPlaylists::of(cx).update(cx, |all, cx| all.hold(who, playlist, request, words, cx));
        self.note(id, Step::Remove(set_id), cx);
        let take_back = move |_: &mut Window, cx: &mut App| {
            if !OwnPlaylists::of(cx).update(cx, |all, cx| all.take_back(id, cx)) {
                Notice::tell("It's too late, the video is gone from the playlist.", cx);
            }
        };
        let title = self.header.as_ref().map(|header| header.title.clone()).unwrap_or_default();
        Notice::offer(format!("Removed from {title}"), "Undo", Rc::new(take_back), cx);
    }

    // To another place among the loaded ones.
    pub(super) fn move_to(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        let id = |index: usize| self.rows.get(index).and_then(|row| row.edits.set_id.clone());
        let Some(set_id) = id(from).filter(|_| from != to) else { return };
        let (after, edit) = if to == 0 {
            let Some(first) = id(0) else { return };
            // YouTube's own command is about the video that was the first one when the page loaded.
            let site = self.rows[from].edits.to_top.as_ref().map(|top| top.edit.clone());
            let site = site.filter(|edit| edit.next() == Some(&first));
            (None, site.unwrap_or_else(|| PlaylistEdit::move_before(&self.id, &set_id, &first)))
        } else {
            let Some(previous) = id(if to > from { to } else { to - 1 }) else { return };
            let edit = PlaylistEdit::move_after(&self.id, &set_id, &previous);
            (Some(previous), edit)
        };
        self.change(Step::Move { set_id, after }, Request::Edit(edit), MOVED, cx);
    }

    pub(super) fn is_order(&self, index: usize, is_selected: bool) -> bool {
        self.marked_order.map_or(is_selected, |marked| marked == index)
    }

    pub(super) fn sort(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(order) = self.header.as_ref().and_then(|header| header.rights.orders.get(index)) else { return };
        if self.is_order(index, order.is_selected) {
            return;
        }
        match order.change.clone() {
            OrderChange::Edit(edit) => {
                let words = Words { subject: "playlist", done: "sorted", success: None };
                self.change(Step::Sort(index), Request::Edit(edit), words, cx);
            }
            OrderChange::View(params) => {
                self.params = Some(params);
                self.reload(cx);
            }
        }
    }

    // Somebody else's playlist, in the person's library.
    pub(super) fn turn_saved(&mut self, cx: &mut Context<Self>) {
        let Some(who) = self.backend.youtube.account().identity() else {
            return cx.emit(PageEvent::Needs(Deed::SavePlaylist));
        };
        let Some(header) = &mut self.header else { return };
        let Some(is_saved) = header.rights.is_saved else { return };
        header.rights.is_saved = Some(!is_saved);
        let clicks = self.saves.clone();
        let sent = keep_playlist(&clicks, &self.backend, who, self.id.clone(), !is_saved, cx);
        cx.spawn(async move |this, cx| {
            let Some(kept) = sent.await else { return };
            cx.update(|cx| {
                // The page can be gone, and the list of playlists be what shows.
                Notice::tell(kept.words, cx);
                OwnPlaylists::of(cx).update(cx, OwnPlaylists::lists_changed);
            });
            let _ = this.update(cx, |this, cx| {
                if let Some(header) = this.header.as_mut().filter(|_| this.saves.is(&clicks)) {
                    header.rights.is_saved = Some(kept.value);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

impl Header {
    fn change(&mut self, change: &DetailsChange) {
        if let Some(title) = &change.title {
            self.title = SharedString::from(title.clone());
        }
        self.rights.privacy = change.privacy.or(self.rights.privacy);
    }
}
