use std::mem::{replace, take};
use std::rc::Rc;

use ferristube_backend::devices::{Listed, MAX_QUEUED, QueueList};
use ferristube_backend::{KnownWords, Word, word};
use ferristube_innertube::{Audience, FoundVideo, KnownVideo};
use ferristube_link::Queue as SharedQueue;
use ferristube_text as text;
use gpui::{Context, EventEmitter, ImageSource, SharedString};
use tokio::sync::Semaphore;

use crate::backend::Backend;
use crate::cards::VideoCard;
use crate::navigation::Place;

// Videos that can't be played, one right after the other, before it gives up.
const MAX_SKIPS: usize = 5;
// Another device can hand over a whole queue at once.
static LOOKUPS: Semaphore = Semaphore::const_new(4);

// What a list shows about a video.
pub struct Facts {
    pub title: SharedString,
    pub channel: Option<SharedString>,
    pub channel_id: Option<SharedString>,
    pub length: Option<SharedString>,
    pub is_live: bool,
    pub thumbnail: Option<ImageSource>,
    // Known to be neither private nor unlisted.
    pub is_public: bool,
}

// A video on its way into the queue. Without facts, the queue looks them up.
#[derive(Clone)]
pub struct Queued {
    pub video_id: SharedString,
    pub facts: Option<Rc<Facts>>,
}

impl From<&SharedString> for Queued {
    fn from(video_id: &SharedString) -> Self {
        Self { video_id: video_id.clone(), facts: None }
    }
}

impl From<&VideoCard> for Queued {
    fn from(video: &VideoCard) -> Self {
        Self { video_id: video.video_id.clone(), facts: Some(video.facts.clone()) }
    }
}

impl From<&String> for Queued {
    fn from(video_id: &String) -> Self {
        Self { video_id: video_id.clone().into(), facts: None }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Spot {
    Next,
    End,
}

#[derive(Clone)]
pub struct Entry {
    pub video: Rc<VideoCard>,
    // It was refused, so it's passed over from now on.
    is_broken: bool,
}

impl Entry {
    pub fn id(&self) -> &SharedString {
        &self.video.video_id
    }

    pub fn place(&self) -> Place {
        Place::video(self.id().to_string())
    }
}

impl Listed for Entry {
    fn id(&self) -> &str {
        &self.video.video_id
    }

    fn is_broken(&self) -> bool {
        self.is_broken
    }
}

type List = QueueList<Entry>;

// Something was taken out, which `Queue::undo` puts back.
pub struct Removed(pub &'static str);

pub struct Queue {
    backend: Backend,
    list: List,
    position: SharedString,
    // Where the playlist goes on that the queue interrupted.
    resume: Option<Place>,
    // The video that is about to play in the place of another one.
    stand_in: Option<String>,
    before: Option<List>,
    skips: usize,
}

impl EventEmitter<Removed> for Queue {}

impl Queue {
    pub fn new(cx: &mut Context<Self>) -> Self {
        cx.observe_global::<KnownWords>(Self::count_anew).detach();
        Self {
            backend: cx.global::<Backend>().clone(),
            list: List::default(),
            position: SharedString::default(),
            resume: None,
            stand_in: None,
            before: None,
            skips: 0,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.list.entries.is_empty()
    }

    pub fn has(&self, video_id: &str) -> bool {
        self.list.index_of(video_id).is_some()
    }

    pub fn entries(&self) -> &[Entry] {
        &self.list.entries
    }

    pub fn current(&self) -> Option<usize> {
        self.list.current()
    }

    // "2 / 5", or how many there are while another video plays.
    pub fn position(&self) -> &SharedString {
        &self.position
    }

    pub fn next(&self) -> Option<&Entry> {
        self.list.next()
    }

    pub fn next_place(&self) -> Option<Place> {
        self.next().map(Entry::place).or_else(|| self.resume.clone())
    }

    // Whether a playlist goes on after the videos that play now.
    pub fn will_resume(&self) -> bool {
        self.resume.is_some()
    }

    // `place` opens next, and what would have followed the video before it follows this one.
    pub fn on_replaced(&mut self, place: &Place) {
        self.stand_in = match place {
            Place::Video { video_id, .. } => Some(video_id.clone()),
            _ => None,
        };
    }

    pub fn previous_place(&self) -> Option<Place> {
        self.list.previous().map(Entry::place)
    }

    // `playing` becomes the first entry of a new queue. Returns what to tell the person.
    pub fn add(&mut self, video: Queued, spot: Spot, playing: Option<Queued>, cx: &mut Context<Self>) -> SharedString {
        if playing.as_ref().is_some_and(|playing| playing.video_id == video.video_id) {
            return text::queue::ALREADY_PLAYING.get().into();
        }
        let known = self.list.index_of(&video.video_id);
        if known.is_none() && self.list.entries.len() >= MAX_QUEUED {
            return text::queue::FULL.get().into();
        }
        if self.is_empty()
            && let Some(playing) = playing
        {
            let entry = self.entry(playing, cx);
            self.list = List { entries: vec![entry], at: 0, is_playing: true };
        }
        let entry = match known {
            Some(index) => Entry { is_broken: false, ..self.list.take(index) },
            None => self.entry(video, cx),
        };
        let index = if spot == Spot::Next { self.list.next_index() } else { self.list.entries.len() };
        self.list.entries.insert(index, entry);
        self.before = None;
        self.change(cx);
        if spot == Spot::Next { text::queue::PLAYING_NEXT.get().into() } else { word(Word::AddedToQueue, cx) }
    }

    fn entry(&self, video: Queued, cx: &mut Context<Self>) -> Entry {
        let Queued { video_id, facts } = video;
        if facts.is_none() {
            self.look_up(video_id.to_string(), cx);
        }
        let found = FoundVideo { video_id: video_id.to_string(), ..FoundVideo::default() };
        let mut card = VideoCard::from(found);
        if let Some(facts) = facts {
            card.title = facts.title.clone();
            card.channel.clone_from(&facts.channel);
            card.channel_id.clone_from(&facts.channel_id);
            card.thumbnail.image.clone_from(&facts.thumbnail);
            card.thumbnail.badge.clone_from(&facts.length);
            card.thumbnail.is_live = facts.is_live;
            card.facts = facts;
        }
        Entry { video: Rc::new(card), is_broken: false }
    }

    fn look_up(&self, video_id: String, cx: &mut Context<Self>) {
        let youtube = self.backend.youtube.clone();
        let load = self.backend.run({
            let video_id = video_id.clone();
            async move {
                let _turn = LOOKUPS.acquire().await?;
                youtube.video_card(&video_id).await
            }
        });
        cx.spawn(async move |this, cx| {
            let found = load.await.unwrap_or_else(|error| {
                log::warn!("a video in the queue has no title: {error:#}");
                let title = format!("youtube.com/watch?v={video_id}");
                let video = FoundVideo { video_id: video_id.clone(), title, ..FoundVideo::default() };
                KnownVideo { video, audience: Audience::Unknown }
            });
            let _ = this.update(cx, |this, cx| {
                let video = Rc::new(VideoCard::from(found));
                let lists = [Some(&mut this.list), this.before.as_mut()];
                for entry in lists.into_iter().flatten().flat_map(|list| &mut list.entries) {
                    if *entry.id() == video_id {
                        entry.video = video.clone();
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    // What the paired devices see of it.
    pub fn shared(&self) -> SharedQueue {
        self.list.shared()
    }

    // With the queue of another device, which hands its video over.
    pub fn take_over(&mut self, queue: &SharedQueue, cx: &mut Context<Self>) {
        let list = List::from_shared(queue, |video| {
            let video_id = SharedString::from(video.id.as_str().to_owned());
            let known = self.list.index_of(&video_id).map(|index| self.list.entries[index].clone());
            known.unwrap_or_else(|| self.entry(Queued { video_id, facts: None }, cx))
        });
        self.replace(list, cx);
    }

    // Plays them from the first one on, in place of what was there.
    pub fn play_all(&mut self, videos: &[Queued], cx: &mut Context<Self>) {
        let entries = videos.iter().take(MAX_QUEUED).map(|video| self.entry(video.clone(), cx)).collect();
        self.replace(List { entries, at: 0, is_playing: true }, cx);
    }

    fn replace(&mut self, list: List, cx: &mut Context<Self>) {
        let before = replace(&mut self.list, list);
        let is_any_lost = before.entries.iter().any(|entry| !self.has(entry.id()));
        self.before = is_any_lost.then_some(before);
        self.resume = None;
        self.change(cx);
        if is_any_lost {
            cx.emit(Removed(text::queue::REPLACED.get()));
        }
    }

    // For every video that is about to load. `resume` is where the playlist goes on that has played until now.
    pub fn on_open(&mut self, place: &Place, resume: Option<Place>, cx: &mut Context<Self>) {
        let (index, playlist) = match place {
            Place::Video { video_id, playlist, .. } => (self.list.index_of(video_id), playlist),
            // Not the queue's video, even if it's the same one.
            Place::Saved(_) => (None, &None),
            _ => return,
        };
        let stand_in = self.stand_in.take();
        let stands_in = matches!(place, Place::Video { video_id, .. } if stand_in.as_ref() == Some(video_id));
        if self.is_empty() {
            self.resume = if stands_in { resume.or(self.resume.take()) } else { None };
            return;
        }
        // The same video can also be opened as a part of a playlist.
        let index = index.filter(|_| playlist.is_none() || index == self.current());
        self.list.follow(index);
        if let Some(index) = index {
            self.list.entries[index].is_broken = false;
        }
        self.resume = if index.is_some() || stands_in { resume.or(self.resume.take()) } else { None };
        self.change(cx);
    }

    pub fn on_loaded(&mut self) {
        self.skips = 0;
    }

    // Returns the title of the entry that can't be played, and what to play instead.
    pub fn on_refused(&mut self, cx: &mut Context<Self>) -> Option<(SharedString, Place)> {
        let current = self.current()?;
        let entry = self.list.entries.get_mut(current)?;
        entry.is_broken = true;
        let title = entry.video.look(cx).0;
        self.skips += 1;
        cx.notify();
        if self.skips > MAX_SKIPS {
            return None;
        }
        Some((title, self.next()?.place()))
    }

    // `to` is where it is afterwards.
    pub fn move_entry(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        let count = self.list.entries.len();
        if from != to && from < count && to < count {
            self.list.move_entry(from, to);
            self.before = None;
            self.change(cx);
        }
    }

    pub fn remove(&mut self, video_id: &str, cx: &mut Context<Self>) {
        let Some(index) = self.list.index_of(video_id) else { return };
        self.before = Some(self.list.clone());
        self.list.take(index);
        self.change(cx);
        cx.emit(Removed(text::queue::REMOVED.get()));
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        if !self.is_empty() {
            self.before = Some(take(&mut self.list));
            self.change(cx);
            cx.emit(Removed(text::queue::CLEARED.get()));
        }
    }

    pub fn can_undo(&self) -> bool {
        self.before.is_some()
    }

    // For when the person can't ask for it any more.
    pub fn forget_removed(&mut self) {
        self.before = None;
    }

    pub fn undo(&mut self, playing: Option<&str>, cx: &mut Context<Self>) {
        let Some(list) = self.before.take() else { return };
        let playing = playing.and_then(|video_id| list.index_of(video_id));
        self.list = List { at: playing.unwrap_or(list.at), is_playing: playing.is_some(), ..list };
        self.change(cx);
    }

    fn change(&mut self, cx: &mut Context<Self>) {
        if self.is_empty() {
            self.resume = None;
        }
        self.count_anew(cx);
    }

    fn count_anew(&mut self, cx: &mut Context<Self>) {
        let count = self.list.entries.len();
        self.position = match self.current() {
            Some(current) => format!("{} / {count}", current + 1).into(),
            None => text::queue::videos(count).into(),
        };
        cx.notify();
    }
}
