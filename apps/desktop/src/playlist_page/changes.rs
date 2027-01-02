use std::collections::VecDeque;
use std::mem::{replace, take};

use ferristube_account::Identity;
use ferristube_innertube::{DetailsChange, EditFailure, FeedKind, PlaylistEdit};
use gpui::{Context, Task};

use super::PlaylistPage;
use super::header::Header;
use super::row::Row;
use crate::library::{changes_of_playlist, on_library_change};
use crate::navigation::{PageEvent, Place};

// What the person changed, sent one after the other. The page shows each one before YouTube has answered.
#[derive(Default)]
pub struct Changes {
    waiting: VecDeque<Change>,
    sending: Option<Task<()>>,
}

const MANUAL: usize = 0;

pub struct Change {
    who: Identity,
    playlist: String,
    // Which time the page was loaded. A later one doesn't show the change by itself.
    visit: usize,
    step: Step,
    request: Request,
    undo: Undo,
    words: Words,
}

// What a change does to the page.
#[derive(Clone)]
pub enum Step {
    Remove(String),
    // Behind another video, or at the top.
    Move { set_id: String, after: Option<String> },
    MoveToEnd(String),
    Details(DetailsChange),
    Library(bool),
    // To the order with this index. Only a page that is loaded again shows it.
    Sort(usize),
    Reload,
    // Another video, by its ID.
    Add(String),
    Delete,
}

#[derive(Clone)]
pub enum Request {
    Edit(PlaylistEdit),
    Details(DetailsChange),
    // Whether it is in the library of the person who is signed in.
    Library(bool),
    Delete,
}

pub enum Undo {
    Nothing,
    Insert { at: usize, row: Box<Row>, was_removed: bool },
    Move { from: usize, to: usize },
    Details(Box<Header>),
    Library(bool),
    Sort(Option<usize>),
}

// What to say about it: "The video wasn't removed."
#[derive(Clone)]
pub struct Words {
    pub subject: &'static str,
    pub done: &'static str,
    pub success: Option<String>,
}

impl PlaylistPage {
    pub(super) fn change(&mut self, step: Step, request: Request, words: Words, cx: &mut Context<Self>) {
        let Some(who) = self.who.clone() else { return };
        self.cancel_drag();
        let undo = self.apply(&step, cx);
        let change = Change { who, playlist: self.id.clone(), visit: self.visit, step, request, undo, words };
        self.changes.waiting.push_back(change);
        self.send_next(cx);
        cx.notify();
    }

    fn send_next(&mut self, cx: &mut Context<Self>) {
        if self.changes.sending.is_some() {
            return;
        }
        let Some(change) = self.changes.waiting.front() else { return };
        let (who, playlist, request) = (change.who.clone(), change.playlist.clone(), change.request.clone());
        let youtube = self.backend.youtube.clone();
        let sent = self.backend.run(async move {
            Ok(match request {
                Request::Edit(edit) => youtube.edit_playlist(&who, &edit).await,
                Request::Details(change) => youtube.change_details(&who, &playlist, &change).await,
                Request::Library(is_saved) => youtube.save_playlist(&who, &playlist, is_saved).await,
                Request::Delete => youtube.delete_playlist(&who, &playlist).await,
            })
        });
        self.changes.sending = Some(cx.spawn(async move |this, cx| {
            let result = sent.await.unwrap_or_else(|error| Err(EditFailure::Unclear(error)));
            let _ = this.update(cx, |this, cx| this.settle(result, cx));
        }));
    }

    fn settle(&mut self, result: Result<(), EditFailure>, cx: &mut Context<Self>) {
        self.changes.sending = None;
        let Some(change) = self.changes.waiting.pop_front() else { return };
        let is_shown = change.visit == self.visit;
        on_library_change(cx);
        if is_shown {
            self.seen_changes = changes_of_playlist(&self.id, cx);
        }
        let Words { subject, done, success } = &change.words;
        let notice = match result {
            Ok(()) => {
                match change.step {
                    Step::Sort(_) | Step::Reload if is_shown => self.reload(cx),
                    Step::Add(_) if is_shown => self.has_added = true,
                    // A video that was put somewhere by hand leaves the playlist's own order.
                    Step::Move { .. } | Step::MoveToEnd(_) if is_shown => {
                        self.marked_order.get_or_insert(MANUAL);
                    }
                    Step::Delete if is_shown => cx.emit(PageEvent::Go(Place::Feed(FeedKind::Playlists))),
                    _ => {}
                }
                success.clone()
            }
            Err(EditFailure::Refused(error)) => {
                log::warn!("YouTube refused a change to a playlist: {error:#}");
                if is_shown {
                    self.offer_again(&change.step, cx);
                    self.take_back(change.undo, cx);
                }
                Some(format!("The {subject} wasn't {done}. Try again."))
            }
            Err(EditFailure::Unclear(error)) => {
                log::warn!("the answer to a change to a playlist got lost: {error:#}");
                let (unsent, others) =
                    take(&mut self.changes.waiting).into_iter().partition(|other| other.visit == change.visit);
                self.changes.waiting = others;
                let unsent: VecDeque<Change> = unsent;
                if is_shown {
                    unsent.iter().for_each(|unsent| self.offer_again(&unsent.step, cx));
                }
                let rest = if unsent.is_empty() { "" } else { " What you changed after that wasn't sent." };
                if is_shown {
                    self.reload(cx);
                }
                Some(format!("YouTube didn't answer, so it's unclear whether the {subject} was {done}.{rest}"))
            }
        };
        if let Some(notice) = notice {
            cx.emit(PageEvent::Notice(notice.into()));
        }
        self.show_added(cx);
        self.send_next(cx);
        cx.notify();
    }

    // The window for adding videos says "Added" as soon as someone clicks.
    fn offer_again(&self, step: &Step, cx: &mut Context<Self>) {
        if let Step::Add(video_id) = step {
            self.add.update(cx, |add, cx| add.take_back(video_id, cx));
        }
    }

    // Undoes a change that was refused, below the later ones.
    fn take_back(&mut self, undo: Undo, cx: &mut Context<Self>) {
        self.cancel_drag();
        let mut later = take(&mut self.changes.waiting);
        let visit = self.visit;
        for change in later.iter_mut().rev().filter(|change| change.visit == visit) {
            let undo = replace(&mut change.undo, Undo::Nothing);
            self.undo(undo, cx);
        }
        self.undo(undo, cx);
        for change in later.iter_mut().filter(|change| change.visit == visit) {
            change.undo = self.apply(&change.step, cx);
        }
        self.changes.waiting = later;
    }

    // For when someone else is signed in. Returns whether something hadn't been sent.
    pub(super) fn drop_unsent(&mut self) -> bool {
        let sent = usize::from(self.changes.sending.is_some());
        let has_unsent = self.changes.waiting.len() > sent;
        self.changes.waiting.truncate(sent);
        has_unsent
    }

    // Whether YouTube still has to hear of a change to what is shown.
    pub(super) fn is_changing(&self) -> bool {
        self.changes.waiting.iter().any(|change| change.visit == self.visit)
    }

    pub(super) fn is_adding(&self) -> bool {
        self.changes.waiting.iter().any(|change| change.visit == self.visit && matches!(change.step, Step::Add(_)))
    }

    pub(super) fn is_deleting(&self) -> bool {
        self.changes.waiting.iter().any(|change| change.visit == self.visit && matches!(change.step, Step::Delete))
    }

    fn apply(&mut self, step: &Step, cx: &mut Context<Self>) -> Undo {
        match step {
            Step::Remove(set_id) => self.position(set_id).map_or(Undo::Nothing, |at| self.take_row(at, true, cx)),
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
            Step::MoveToEnd(set_id) => {
                let Some(from) = self.position(set_id) else { return Undo::Nothing };
                if self.next.is_some() {
                    // It comes back once the page has loaded that far.
                    return self.take_row(from, false, cx);
                }
                let to = self.rows.len() - 1;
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
            Step::Library(is_saved) => {
                let old = self.header.as_mut().and_then(|header| header.rights.is_saved.replace(*is_saved));
                old.map_or(Undo::Nothing, Undo::Library)
            }
            Step::Sort(order) => Undo::Sort(self.marked_order.replace(*order)),
            Step::Reload | Step::Add(_) | Step::Delete => Undo::Nothing,
        }
    }

    fn undo(&mut self, undo: Undo, cx: &mut Context<Self>) {
        match undo {
            Undo::Nothing => {}
            Undo::Insert { at, row, was_removed } => self.put_row(at.min(self.rows.len()), *row, was_removed, cx),
            Undo::Library(is_saved) => {
                if let Some(header) = &mut self.header {
                    header.rights.is_saved = Some(is_saved);
                }
            }
            Undo::Sort(order) => self.marked_order = order,
            Undo::Move { from, to } if to < self.rows.len() && from < self.rows.len() => {
                self.move_row(to, from, cx);
            }
            Undo::Move { .. } => {}
            Undo::Details(old) => {
                self.header = Some(*old);
                self.count_again();
                self.list.remeasure_items(0..1);
            }
        }
    }

    pub(super) fn position(&self, set_id: &str) -> Option<usize> {
        self.rows.iter().position(|row| row.edits.set_id.as_deref() == Some(set_id))
    }
}
