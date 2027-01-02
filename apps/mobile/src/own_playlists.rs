use std::collections::VecDeque;
use std::mem::take;
use std::time::Duration;

use ferristube_account::Identity;
use ferristube_backend::Backend;
use ferristube_innertube::{DetailsChange, EditFailure, PlaylistEdit};
use ferristube_text::{self as text, Text};
use futures::channel::oneshot::{Receiver, Sender, channel};
use gpui::{App, AppContext, Context, Entity, EventEmitter, Global, SharedString, Task};

use crate::notice::{Notice, OFFER_STAYS};

// A change that can be taken back waits for as long as the button for it shows, and a little longer.
const HELD: Duration = OFFER_STAYS.saturating_add(Duration::from_millis(400));

// Every change to the person's playlists that YouTube hasn't answered yet, for all pages. They go out one after the
// other, each of them once, and only for whoever made it. A page can be closed meanwhile.
pub struct OwnPlaylists {
    backend: Backend,
    waiting: VecDeque<Change>,
    sending: Option<Task<()>>,
    // The one that can still be taken back without YouTube ever hearing of it.
    held: Option<(u64, Task<()>)>,
    last: u64,
    // Who wants to know once nothing is waiting.
    listeners: Vec<Sender<()>>,
}

struct Change {
    id: u64,
    who: Identity,
    playlist: String,
    request: Request,
    words: Words,
}

#[derive(Clone)]
pub enum Request {
    Edit(PlaylistEdit),
    Details(DetailsChange),
    // Puts a video in, or takes it out wherever it is.
    Save { video: String, is_wanted: bool },
    Delete,
}

// What the person wanted, for what to say if it didn't work.
#[derive(Clone, Copy)]
pub enum Wish {
    Change,
    Delete,
    Sort,
    MoveVideo,
    RemoveVideo,
}

impl Wish {
    fn refused(self) -> Text {
        match self {
            Self::Change => text::playlist::NOT_CHANGED,
            Self::Delete => text::playlist::NOT_DELETED,
            Self::Sort => text::playlist::NOT_SORTED,
            Self::MoveVideo => text::playlist::NOT_MOVED,
            Self::RemoveVideo => text::playlist::NOT_REMOVED,
        }
    }

    fn unclear(self) -> Text {
        match self {
            Self::Change => text::playlist::CHANGE_UNCLEAR,
            Self::Delete => text::playlist::DELETE_UNCLEAR,
            Self::Sort => text::playlist::SORT_UNCLEAR,
            Self::MoveVideo => text::playlist::MOVE_UNCLEAR,
            Self::RemoveVideo => text::playlist::REMOVE_UNCLEAR,
        }
    }
}

#[derive(Clone)]
pub struct Words {
    pub wish: Wish,
    pub success: Option<SharedString>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Done,
    // Nothing was changed.
    Refused,
    // The answer got lost.
    Unclear,
    // It never went out.
    Unsent,
}

pub enum PlaylistEvent {
    Answered { id: u64, playlist: String, outcome: Outcome },
    // There is a new one, or one is gone or looks different.
    ListsChanged,
}

struct All(Entity<OwnPlaylists>);

impl Global for All {}

impl EventEmitter<PlaylistEvent> for OwnPlaylists {}

impl OwnPlaylists {
    pub fn start(cx: &mut App) {
        let backend = cx.global::<Backend>().clone();
        let all = cx.new(|_| Self {
            backend,
            waiting: VecDeque::new(),
            sending: None,
            held: None,
            last: 0,
            listeners: Vec::new(),
        });
        cx.set_global(All(all));
    }

    pub fn of(cx: &App) -> Entity<Self> {
        cx.global::<All>().0.clone()
    }

    // Returns its number, which `Answered` has too.
    pub fn send(
        &mut self,
        who: Identity,
        playlist: String,
        request: Request,
        words: Words,
        cx: &mut Context<Self>,
    ) -> u64 {
        self.last += 1;
        let id = self.last;
        self.waiting.push_back(Change { id, who, playlist, request, words });
        self.send_next(cx);
        id
    }

    // For a change that the person gets a moment to take back.
    pub fn hold(
        &mut self,
        who: Identity,
        playlist: String,
        request: Request,
        words: Words,
        cx: &mut Context<Self>,
    ) -> u64 {
        // The button for the last one is gone.
        self.release(cx);
        let id = self.last + 1;
        let timer = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(HELD).await;
            let _ = this.update(cx, |this, cx| {
                // The task that this runs in would be dropped with it.
                if let Some((_, timer)) = this.held.take_if(|(held, _)| *held == id) {
                    timer.detach();
                    this.send_next(cx);
                }
            });
        });
        self.held = Some((id, timer));
        self.send(who, playlist, request, words, cx)
    }

    // Returns false if it's too late.
    pub fn take_back(&mut self, id: u64, cx: &mut Context<Self>) -> bool {
        if self.held.take_if(|(held, _)| *held == id).is_none() {
            return false;
        }
        if let Some(place) = self.waiting.iter().position(|change| change.id == id)
            && let Some(change) = self.waiting.remove(place)
        {
            cx.emit(PlaylistEvent::Answered { id, playlist: change.playlist, outcome: Outcome::Unsent });
        }
        self.send_next(cx);
        true
    }

    // Nobody can take it back any more, or the system may soon end the app.
    pub fn release(&mut self, cx: &mut Context<Self>) {
        if self.held.take().is_some() {
            self.send_next(cx);
        }
    }

    // For whoever asks YouTube what is in them, which has to know of every change first.
    pub fn settled(&mut self, cx: &mut Context<Self>) -> Receiver<()> {
        let (tell, told) = channel();
        self.listeners.push(tell);
        self.release(cx);
        self.send_next(cx);
        told
    }

    // Somebody else is signed in now, or nobody.
    pub fn drop_unsent(&mut self, cx: &mut Context<Self>) {
        self.held = None;
        let sent = usize::from(self.sending.is_some()).min(self.waiting.len());
        let unsent = self.waiting.split_off(sent);
        if !unsent.is_empty() {
            Notice::tell(text::playlist::UNSENT_ACCOUNT.get(), cx);
        }
        for Change { id, playlist, .. } in unsent {
            cx.emit(PlaylistEvent::Answered { id, playlist, outcome: Outcome::Unsent });
        }
        self.send_next(cx);
    }

    pub fn lists_changed(&mut self, cx: &mut Context<Self>) {
        cx.emit(PlaylistEvent::ListsChanged);
    }

    fn send_next(&mut self, cx: &mut Context<Self>) {
        if self.waiting.is_empty() {
            for listener in self.listeners.drain(..) {
                let _ = listener.send(());
            }
        }
        let Some(change) = self.waiting.front().filter(|_| self.sending.is_none()) else { return };
        if self.held.as_ref().is_some_and(|(held, _)| *held == change.id) {
            return;
        }
        let (who, playlist, request) = (change.who.clone(), change.playlist.clone(), change.request.clone());
        let youtube = self.backend.youtube.clone();
        let sent = self.backend.run(async move {
            Ok(match request {
                Request::Edit(edit) => youtube.edit_playlist(&who, &edit).await,
                Request::Details(change) => youtube.change_details(&who, &playlist, &change).await,
                Request::Save { video, is_wanted } => youtube.set_saved(&who, &playlist, &video, is_wanted).await,
                Request::Delete => youtube.delete_playlist(&who, &playlist).await,
            })
        });
        self.sending = Some(cx.spawn(async move |this, cx| {
            let result = sent.await.unwrap_or_else(|error| Err(EditFailure::Unclear(error)));
            let _ = this.update(cx, |this, cx| this.settle(result, cx));
        }));
    }

    fn settle(&mut self, result: Result<(), EditFailure>, cx: &mut Context<Self>) {
        // It runs in the task that this would drop.
        if let Some(sending) = self.sending.take() {
            sending.detach();
        }
        let Some(Change { id, playlist, words, .. }) = self.waiting.pop_front() else { return };
        let Words { wish, success } = words;
        let (outcome, notice) = match result {
            Ok(()) => (Outcome::Done, success),
            Err(EditFailure::Refused(error)) => {
                log::warn!("YouTube refused a change to a playlist: {error:#}");
                (Outcome::Refused, Some(wish.refused().get().into()))
            }
            Err(EditFailure::Unclear(error)) => {
                log::warn!("the answer to a change to a playlist got lost: {error:#}");
                (Outcome::Unclear, None)
            }
        };
        cx.emit(PlaylistEvent::Answered { id, playlist: playlist.clone(), outcome });
        if outcome == Outcome::Unclear {
            // The later ones were made for a playlist that nobody knows any more.
            let is_it = |change: &Change| change.playlist == playlist;
            let (unsent, others): (VecDeque<_>, VecDeque<_>) = take(&mut self.waiting).into_iter().partition(is_it);
            self.waiting = others;
            self.held.take_if(|(held, _)| unsent.iter().any(|change| change.id == *held));
            let unclear = wish.unclear().get();
            let text = match unsent.is_empty() {
                true => unclear.to_owned(),
                false => format!("{unclear} {}", text::playlist::REST_UNSAVED.get()),
            };
            Notice::tell(text, cx);
            for Change { id, playlist, .. } in unsent {
                cx.emit(PlaylistEvent::Answered { id, playlist, outcome: Outcome::Unsent });
            }
        } else if let Some(notice) = notice {
            Notice::tell(notice, cx);
        }
        if outcome != Outcome::Refused {
            self.lists_changed(cx);
        }
        self.send_next(cx);
    }
}
