use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use parking_lot::Mutex;
use tokio::sync::mpsc::Sender as AskSender;
use tokio::sync::watch::Sender;

use crate::bindings::picture::{Availability, WatchedArea};
use crate::bindings::types::{Caption, Card, Chapter, Marker, NowPlaying, Refusal, Setting, Spot};
use crate::inbox::Inbox;
use crate::limits::{LOG_LINE, LOG_LINES};
use crate::permissions::Slot;
use crate::picture::Wanted;
use crate::store::Store;
use crate::text::{clean, is_longer};
use crate::trouble::Trouble;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shown {
    pub status: Status,
    // In the order in which they first appeared.
    pub cards: Vec<ShownCard>,
    // For the video that plays.
    pub spots: Arc<[Spot]>,
    pub markers: Arc<[Marker]>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ShownCard {
    pub card: Arc<Card>,
    // Where it goes until the person moves it, if that isn't the extension's first slot.
    pub slot: Option<Slot>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Status {
    #[default]
    Starting,
    Running,
    // It failed too often, and stays off until someone switches it on again.
    Off(Trouble),
}

// What an extension wants from the app.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ask {
    // To load the captions of what plays, and to pass them on.
    Captions,
    Play,
    Pause,
    Seek(f64),
    // The one that plays, a video or an ad. A skipped ad never counts as watched.
    Skip,
    SetMuted(bool),
    // To ask again about everything on the page.
    RefreshPages,
}

// Between the app and the thread that runs an extension. Nobody holds a lock while the extension runs.
pub struct Shared {
    pub inbox: Inbox,
    pub playing: Mutex<Playing>,
    pub settings: Mutex<BTreeMap<String, Setting>>,
    pub store: Mutex<Store>,
    pub shown: Sender<Shown>,
    pub wanted: Sender<Wanted>,
    pub availability: Mutex<Availability>,
    log: Mutex<VecDeque<String>>,
    asks: AskSender<Ask>,
    // Before that, the thread compiles and has nothing to save.
    pub is_compiled: AtomicBool,
    // The bits of an `f64`.
    position: AtomicU64,
}

#[derive(Default)]
pub struct Playing {
    pub now: Option<NowPlaying>,
    pub chapters: Arc<[Chapter]>,
    pub captions: Option<Arc<[Caption]>>,
    pub has_asked_for_captions: bool,
    // Nothing until the page has loaded.
    pub description: Option<Arc<str>>,
    pub published: Option<Arc<str>>,
}

impl Shared {
    pub fn new(store: Store, settings: BTreeMap<String, Setting>, asks: AskSender<Ask>) -> Self {
        Self {
            inbox: Inbox::default(),
            playing: Mutex::default(),
            settings: Mutex::new(settings),
            store: Mutex::new(store),
            shown: Sender::new(Shown::default()),
            wanted: Sender::new(Wanted::default()),
            availability: Mutex::new(Availability::Nothing),
            log: Mutex::default(),
            asks,
            is_compiled: AtomicBool::default(),
            position: AtomicU64::default(),
        }
    }

    pub fn position(&self) -> f64 {
        f64::from_bits(self.position.load(Ordering::Relaxed))
    }

    pub fn set_position(&self, position: f64) {
        self.position.store(position.to_bits(), Ordering::Relaxed);
    }

    pub fn ask(&self, ask: Ask) -> Result<(), Refusal> {
        self.asks.try_send(ask).map_err(|_| Refusal::TooOften)
    }

    pub fn watch(&self, areas: Arc<[WatchedArea]>) {
        self.want(|_| Some(Wanted::new(areas)));
    }

    // For another video, so that nothing of the one before comes after it.
    pub fn watch_anew(&self) {
        self.want(|now| (!now.areas.is_empty()).then(|| Wanted::new(now.areas.clone())));
    }

    // The app and the extension can both do this at once. In one step, neither brings back what the other has replaced,
    // and the inbox always expects what is wanted.
    fn want(&self, change: impl FnOnce(&Wanted) -> Option<Wanted>) {
        self.wanted.send_if_modified(|wanted| {
            let Some(new) = change(wanted) else { return false };
            self.inbox.expect_pictures(new.revision);
            *wanted = new;
            true
        });
    }

    // Takes away all that it drew, and what it wanted to see.
    pub fn restart(&self, status: Status) {
        self.want(|_| Some(Wanted::default()));
        self.shown.send_replace(Shown { status, ..Shown::default() });
    }

    pub fn write_log(&self, mut line: String) {
        clean(&mut line);
        if is_longer(&line, LOG_LINE) {
            line = line.chars().take(LOG_LINE).collect();
        }
        let mut lines = self.log.lock();
        if lines.len() >= LOG_LINES {
            lines.pop_front();
        }
        lines.push_back(line);
    }

    pub fn log(&self) -> Vec<String> {
        self.log.lock().iter().cloned().collect()
    }

    pub fn save_store(&self) {
        if let Err(error) = self.store.lock().save() {
            log::warn!("what an extension keeps wasn't saved: {error:#}");
        }
    }
}
