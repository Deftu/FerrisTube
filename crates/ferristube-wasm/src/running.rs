use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread::JoinHandle;

use ferristube_extension::Value;
use tokio::runtime::Handle;
use tokio::sync::oneshot::{Receiver, channel};
use tokio::sync::watch::Receiver as ShownReceiver;
use tokio::time::timeout;

use crate::bindings::types::{Caption, Chapter, Decision, ItemChange, NowPlaying, PageItem, Place, Press, Upcoming};
use crate::inbox::Question;
use crate::limits::HOOK;
use crate::manifest::Manifest;
use crate::settings::values;
use crate::shared::{Playing, Shared, Shown, Status};

// An extension that is switched on. None of this waits for it, and dropping it stops it.
pub struct Running {
    manifest: Manifest,
    shared: Arc<Shared>,
    runtime: Handle,
    thread: Option<JoinHandle<()>>,
    // The position that it last heard of, as the bits of an `f64`.
    told: AtomicU64,
}

impl Running {
    pub(crate) fn new(manifest: Manifest, shared: Arc<Shared>, runtime: Handle, thread: JoinHandle<()>) -> Self {
        Self { manifest, shared, runtime, thread: Some(thread), told: AtomicU64::default() }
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
        if id(&playing.now) != id(&now) {
            *playing = Playing::default();
            self.shared.shown.send_if_modified(|shown| {
                let had_any = !shown.markers.is_empty() || !shown.spots.is_empty();
                (shown.markers, shown.spots) = (Arc::default(), Arc::default());
                had_any
            });
        }
        playing.now = now;
        drop(playing);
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

    // Plays it unless there is an answer in time.
    pub async fn before_play(&self, upcoming: Upcoming) -> Decision {
        if !self.manifest.permissions.control || !self.is_running() {
            return Decision::default();
        }
        let (sender, answer) = channel();
        self.shared.inbox.ask(Question::BeforePlay(upcoming, sender));
        self.in_time(answer).await.unwrap_or_default()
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
        self.shared.inbox.stop();
        let is_compiled = self.shared.is_compiled.load(Ordering::Acquire);
        if is_compiled && self.thread.take().is_some_and(|thread| thread.join().is_err()) {
            log::error!("the thread of the extension {} crashed", self.manifest.id);
        }
    }

    fn is_running(&self) -> bool {
        self.shared.shown.borrow().status == Status::Running
    }

    async fn in_time<T>(&self, answer: Receiver<T>) -> Option<T> {
        // The timer belongs to Tokio, and whoever waits for this may not.
        let answer = {
            let _entered = self.runtime.enter();
            timeout(HOOK, answer)
        };
        answer.await.ok()?.ok()
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.shared.inbox.stop();
    }
}
