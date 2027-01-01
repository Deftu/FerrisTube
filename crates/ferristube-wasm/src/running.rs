use std::collections::BTreeMap;
use std::mem::replace;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread::JoinHandle;
use std::time::Duration;

use ferristube_extension::Value;
use tokio::runtime::Handle;
use tokio::sync::oneshot::{Receiver, channel};
use tokio::sync::watch::Receiver as ShownReceiver;
use tokio::time::timeout;

use crate::bindings::picture::Availability;
use crate::bindings::types::{Caption, Chapter, Decision, ItemChange, NowPlaying, PageItem, Place, Press, Upcoming};
use crate::inbox::Question;
use crate::manifest::Manifest;
use crate::picture::{Wanted, Watching};
use crate::settings::values;
use crate::shared::{Playing, Shared, Shown, Status};

// An extension that is switched on. None of this waits for it, and dropping it stops it.
pub struct Running {
    manifest: Manifest,
    shared: Arc<Shared>,
    runtime: Handle,
    // How long anybody waits for its answers.
    hook: Duration,
    thread: Option<JoinHandle<()>>,
    // The position that it last heard of, as the bits of an `f64`.
    told: AtomicU64,
}

impl Running {
    pub(crate) fn new(
        manifest: Manifest,
        shared: Arc<Shared>,
        runtime: Handle,
        hook: Duration,
        thread: JoinHandle<()>,
    ) -> Self {
        Self { manifest, shared, runtime, hook, thread: Some(thread), told: AtomicU64::default() }
    }

    pub fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    // What it draws, and how it's doing.
    pub fn shown(&self) -> ShownReceiver<Shown> {
        self.shared.shown.subscribe()
    }

    // For the person who writes it.
    pub fn log(&self) -> Vec<String> {
        self.shared.log()
    }

    // For another video or another state. For the position alone there is `set_position`.
    pub fn set_playing(&self, now: Option<NowPlaying>) {
        if !self.manifest.permissions.playing {
            return;
        }
        self.shared.set_position(now.as_ref().map_or(0.0, |now| now.position));
        let mut playing = self.shared.playing.lock();
        let id = |now: &Option<NowPlaying>| now.as_ref().map(|now| now.video.id.clone());
        let is_new = id(&playing.now) != id(&now);
        if is_new {
            *playing = Playing::default();
            self.shared.shown.send_if_modified(|shown| {
                let had_any = !shown.markers.is_empty() || !shown.spots.is_empty();
                (shown.markers, shown.spots) = (Arc::default(), Arc::default());
                had_any
            });
        }
        playing.now = now;
        drop(playing);
        if is_new {
            self.shared.watch_anew();
        }
        self.shared.inbox.change_playing();
    }

    pub fn set_chapters(&self, chapters: Arc<[Chapter]>) {
        if self.manifest.permissions.playing {
            self.shared.playing.lock().chapters = chapters;
            self.shared.inbox.change_playing();
        }
    }

    pub fn set_captions(&self, captions: Arc<[Caption]>) {
        if self.manifest.permissions.playing {
            self.shared.playing.lock().captions = Some(captions);
            self.shared.inbox.change_playing();
        }
    }

    // `published` is written like 2026-03-05.
    pub fn set_details(&self, description: Arc<str>, published: Option<Arc<str>>) {
        if self.manifest.permissions.playing {
            let mut playing = self.shared.playing.lock();
            (playing.description, playing.published) = (Some(description), published);
            drop(playing);
            self.shared.inbox.change_playing();
        }
    }

    // Changes whenever it wants to see something else.
    pub fn wanted(&self) -> ShownReceiver<Wanted> {
        self.shared.wanted.subscribe()
    }

    // Of what it wants to see now, and 0 for nothing.
    pub fn watched_revision(&self) -> u64 {
        let wanted = self.shared.wanted.borrow();
        if wanted.areas.is_empty() { 0 } else { wanted.revision }
    }

    pub fn watching(&self) -> Watching {
        Watching::new(self.shared.wanted.borrow().clone(), self.shared.clone())
    }

    pub fn set_availability(&self, availability: Availability) {
        if self.manifest.permissions.picture
            && replace(&mut *self.shared.availability.lock(), availability) != availability
        {
            // What is still on its way is no longer for it.
            if availability != Availability::Ready {
                self.shared.watch_anew();
            }
            self.shared.inbox.change_playing();
        }
    }

    pub fn availability(&self) -> Availability {
        *self.shared.availability.lock()
    }

    // Cheap enough for every frame.
    pub fn set_position(&self, position: f64) {
        if !self.manifest.permissions.playing {
            return;
        }
        self.shared.set_position(position);
        if (position - f64::from_bits(self.told.load(Ordering::Relaxed))).abs() >= 1.0 {
            self.told.store(position.to_bits(), Ordering::Relaxed);
            self.shared.inbox.move_to(position);
        }
    }

    pub fn set_settings(&self, saved: &BTreeMap<String, Value>, secrets: &BTreeMap<String, String>) {
        *self.shared.settings.lock() = values(&self.manifest.settings, saved, secrets);
        self.shared.inbox.change_settings();
    }

    // For the `tell` action of something on one of its cards or spots.
    pub fn press(&self, source: &str, text: &str) {
        self.shared.inbox.press(Press { source: source.to_owned(), text: text.to_owned() });
    }

    // Asks right away. Plays it unless there is an answer in time.
    pub fn before_play(&self, upcoming: Upcoming) -> impl Future<Output = Decision> + use<> {
        let is_asked = self.manifest.permissions.control && self.is_running();
        let answer = is_asked.then(|| {
            let (sender, answer) = channel();
            self.shared.inbox.ask(Question::BeforePlay(upcoming, sender));
            self.in_time(answer)
        });
        async move {
            match answer {
                Some(answer) => answer.await.unwrap_or_default(),
                None => Decision::default(),
            }
        }
    }

    // Changes nothing unless there is an answer in time.
    pub async fn look_at(&self, place: Place, items: Vec<PageItem>) -> Vec<ItemChange> {
        if !self.manifest.permissions.pages || items.is_empty() || !self.is_running() {
            return Vec::new();
        }
        let (sender, answer) = channel();
        self.shared.inbox.ask(Question::LookAt(place, items, sender));
        self.in_time(answer).await.unwrap_or_default()
    }

    // Waits until its store is on disk, so not for the thread that draws. One that still compiles ends by itself.
    pub fn stop(mut self) {
        log::info!("the extension {} is switched off", self.manifest.id);
        self.shared.inbox.stop();
        let is_compiled = self.shared.is_compiled.load(Ordering::Acquire);
        if is_compiled && self.thread.take().is_some_and(|thread| thread.join().is_err()) {
            log::error!("the thread of the extension {} crashed", self.manifest.id);
        }
    }

    // It has no say in anything until it's done.
    pub fn is_starting(&self) -> bool {
        self.shared.shown.borrow().status == Status::Starting
    }

    fn is_running(&self) -> bool {
        self.shared.shown.borrow().status == Status::Running
    }

    fn in_time<T>(&self, answer: Receiver<T>) -> impl Future<Output = Option<T>> + use<T> {
        // The timer belongs to Tokio, and whoever waits for this may not.
        let answer = {
            let _entered = self.runtime.enter();
            timeout(self.hook, answer)
        };
        async move { answer.await.ok()?.ok() }
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.shared.inbox.stop();
    }
}
