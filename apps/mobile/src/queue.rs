use std::collections::HashSet;
use std::mem::{replace, take};
use std::rc::Rc;

use ferristube_backend::devices::{Listed, MAX_QUEUED, QueueList};
use ferristube_backend::{Backend, Word, word};
use ferristube_link::{Queue as SharedQueue, VideoId};
use ferristube_text as text;
use gpui::{Context, SharedString};
use tokio::sync::Semaphore;

use crate::video::Video;

// Videos that can't be played, one right after the other, before it gives up.
pub const MAX_SKIPS: usize = 5;
// A computer can hand over a whole queue at once.
static LOOKUPS: Semaphore = Semaphore::const_new(4);

#[derive(Clone)]
pub struct Entry {
    pub video: Rc<Video>,
    is_broken: bool,
}

impl Listed for Entry {
    fn id(&self) -> &str {
        &self.video.id
    }

    fn is_broken(&self) -> bool {
        self.is_broken
    }

    fn is_local(&self) -> bool {
        self.video.is_download
    }
}

type List = QueueList<Entry>;

// What plays next, before anything that YouTube suggests. It moves between the devices along with the video.
#[derive(Default)]
pub struct Queue {
    list: List,
    before: Option<List>,
    skips: usize,
}

impl Queue {
    pub fn entries(&self) -> &[Entry] {
        &self.list.entries
    }

    pub fn current(&self) -> Option<usize> {
        self.list.current()
    }

    pub fn next(&self) -> Option<Rc<Video>> {
        self.list.next().map(|entry| entry.video.clone())
    }

    pub fn previous(&self) -> Option<Rc<Video>> {
        self.list.previous().map(|entry| entry.video.clone())
    }

    // `playing` becomes the first entry of a new queue. Returns what to tell the person.
    pub fn add(
        &mut self,
        video: Rc<Video>,
        is_next: bool,
        playing: Option<Rc<Video>>,
        cx: &mut Context<Self>,
    ) -> SharedString {
        if playing.as_ref().is_some_and(|playing| playing.id == video.id) {
            return text::queue::ALREADY_PLAYING_SHORT.get().into();
        }
        let known = self.list.index_of(&video.id);
        if known.is_none() && self.list.entries.len() >= MAX_QUEUED {
            return text::queue::FULL_SHORT.get().into();
        }
        if self.list.entries.is_empty()
            && let Some(playing) = playing
        {
            self.list = List { entries: vec![Self::entry(playing, cx)], at: 0, is_playing: true };
        }
        let entry = match known {
            Some(index) => Entry { is_broken: false, ..self.list.take(index) },
            None => Self::entry(video, cx),
        };
        let index = if is_next { self.list.next_index() } else { self.list.entries.len() };
        self.list.entries.insert(index, entry);
        self.before = None;
        cx.notify();
        if is_next { text::queue::PLAYING_NEXT.get().into() } else { word(Word::AddedToQueue, cx) }
    }

    fn entry(video: Rc<Video>, cx: &Context<Self>) -> Entry {
        if video.title.is_empty() {
            Self::look_up(video.id.clone(), cx);
        }
        Entry { video, is_broken: false }
    }

    fn look_up(id: SharedString, cx: &Context<Self>) {
        let backend = cx.global::<Backend>();
        let youtube = backend.youtube.clone();
        let wanted = id.to_string();
        let load = backend.run(async move {
            let _turn = LOOKUPS.acquire().await?;
            youtube.video_card(&wanted).await
        });
        cx.spawn(async move |this, cx| {
            let video = match load.await {
                Ok(card) => Rc::new(Video::from(card.video)),
                Err(error) => {
                    log::warn!("a video in the queue: {error:#}");
                    return;
                }
            };
            let _ = this.update(cx, |this, cx| {
                let lists = [Some(&mut this.list), this.before.as_mut()];
                for entry in lists.into_iter().flatten().flat_map(|list| &mut list.entries) {
                    if entry.video.id == id {
                        entry.video = video.clone();
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn shared(&self) -> SharedQueue {
        self.list.shared()
    }

    // With that of the computer, which hands its video over.
    pub fn take_over(&mut self, queue: &SharedQueue, cx: &mut Context<Self>) {
        let list = List::from_shared(queue, |video| {
            let known = self.list.index_of(video.id.as_str()).map(|index| self.list.entries[index].clone());
            known.unwrap_or_else(|| Self::entry(Rc::new(Video::with_id(video.id.to_string())), cx))
        });
        let before = replace(&mut self.list, list);
        let is_any_lost = before.entries.iter().any(|entry| self.list.index_of(entry.id()).is_none());
        self.before = is_any_lost.then_some(before);
        cx.notify();
    }

    // For every video that is about to load.
    pub fn on_open(&mut self, video: &Video, cx: &mut Context<Self>) {
        if self.list.entries.is_empty() {
            return;
        }
        // The same one can also be opened from the downloads, or as a part of a playlist.
        let is_it = |index: &usize| self.list.entries[*index].is_local() || !video.is_download;
        let index = self.list.index_of(&video.id).filter(|index| video.playlist.is_none() && is_it(index));
        self.list.follow(index);
        if let Some(index) = index {
            self.list.entries[index].is_broken = false;
        }
        cx.notify();
    }

    pub fn on_loaded(&mut self) {
        self.skips = 0;
    }

    // Returns what to play instead of the one that can't be played.
    pub fn on_refused(&mut self, cx: &mut Context<Self>) -> Option<Rc<Video>> {
        let current = self.list.current()?;
        self.list.entries.get_mut(current)?.is_broken = true;
        self.skips += 1;
        cx.notify();
        if self.skips > MAX_SKIPS { None } else { self.next() }
    }

    // `to` is where it is afterwards.
    pub fn move_entry(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        let count = self.list.entries.len();
        if from != to && from < count && to < count {
            self.list.move_entry(from, to);
            self.before = None;
            cx.notify();
        }
    }

    pub fn move_to(&mut self, video_id: &str, to: usize, cx: &mut Context<Self>) {
        if let Some(from) = self.list.index_of(video_id) {
            let to = self.list.full_place(from, to);
            self.move_entry(from, to, cx);
        }
    }

    // It goes on somewhere else, except for what only this phone has, and for what wasn't sent.
    pub fn hand_away(&mut self, kept: &HashSet<VideoId>, cx: &mut Context<Self>) {
        let is_kept = |entry: &Entry| VideoId::new(entry.id()).is_some_and(|id| kept.contains(&id));
        self.list.entries.retain(|entry| entry.is_local() || is_kept(entry));
        self.list = List { at: 0, is_playing: false, ..take(&mut self.list) };
        self.before = None;
        cx.notify();
    }

    pub fn remove(&mut self, video_id: &str, cx: &mut Context<Self>) {
        let Some(index) = self.list.index_of(video_id) else { return };
        self.before = Some(self.list.clone());
        self.list.take(index);
        cx.notify();
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        if !self.list.entries.is_empty() {
            self.before = Some(take(&mut self.list));
            cx.notify();
        }
    }

    // Puts back what was removed, cleared or replaced last.
    pub fn undo(&mut self, playing: Option<&str>, cx: &mut Context<Self>) {
        let Some(list) = self.before.take() else { return };
        let playing = playing.and_then(|video_id| list.index_of(video_id));
        self.list = List { at: playing.unwrap_or(list.at), is_playing: playing.is_some(), ..list };
        cx.notify();
    }
}
