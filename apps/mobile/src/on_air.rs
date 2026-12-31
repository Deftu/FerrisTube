use ferristube_media_sys::{Controls, Media, Press};
use futures::StreamExt;
use gpui::{Context, EventEmitter, SharedString, Task};

use crate::Phone;
use crate::listening::{Listening, Why};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Video,
    Short,
}

// A button of the notification, the lock screen or the headphones, for whatever the phone shows as playing.
pub struct Pressed {
    pub on: Source,
    pub press: Press,
    // Nobody pressed anything: this is why it has to pause, or why it was paused and may go on.
    pub by_itself: Option<Why>,
}

// The notification, the lock screen and the buttons of headphones. While something plays, the phone also keeps other apps
// quiet and its screen on.
#[derive(Default)]
pub struct OnAir {
    controls: Option<Controls>,
    presses: Option<Task<()>>,
    awake: Option<(Source, Task<()>)>,
    has_failed: bool,
    pub source: Option<Source>,
    told: Option<Told>,
    pub listening: Listening,
}

// What the phone has to hear about as soon as it changes.
#[derive(PartialEq)]
pub struct Told {
    pub id: SharedString,
    pub is_playing: bool,
    pub is_ad: bool,
    pub has_next: bool,
    pub has_previous: bool,
}

impl EventEmitter<Pressed> for OnAir {}

impl OnAir {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let mut this = Self { listening: Listening::new(cx), ..Self::default() };
        this.watch_ears(cx);
        this
    }

    pub fn knows(&self, source: Source, now: &Told) -> bool {
        self.source == Some(source) && self.told.as_ref() == Some(now)
    }

    // Has to follow every change, and costs nothing while there is none.
    pub fn tell(&mut self, source: Source, now: Told, media: impl FnOnce() -> Media, cx: &mut Context<Self>) {
        let is_ours = self.source == Some(source);
        // Until something has played, the buttons belong to other apps, or to what played last.
        if self.knows(source, &now) || (!now.is_playing && (!is_ours || self.controls.is_none())) {
            return;
        }
        self.start(cx);
        if let Some(controls) = &self.controls {
            controls.show(media());
        }
        if !is_ours {
            self.listening.forget();
        }
        self.listening.follow(now.is_playing);
        self.source = Some(source);
        self.told = Some(now);
        self.watch_ears(cx);
    }

    pub fn stay_awake(&mut self, source: Source, is_playing: bool, cx: &mut Context<Self>) {
        let is_ours = self.awake.as_ref().is_some_and(|(awake, _)| *awake == source);
        if is_playing == is_ours {
            return;
        }
        self.awake = is_playing.then(|| {
            let guard = cx.prevent_idle_sleep("A video plays");
            let held = cx.spawn(async move |_, _| {
                // Held until this task is dropped.
                let _guard = guard.await;
                std::future::pending::<()>().await;
            });
            (source, held)
        });
    }

    pub fn clear(&mut self, source: Source, cx: &Context<Self>) {
        self.awake.take_if(|(awake, _)| *awake == source);
        if self.source.take_if(|current| *current == source).is_none() {
            return;
        }
        self.told = None;
        self.listening.forget();
        self.watch_ears(cx);
        if let Some(controls) = &self.controls {
            controls.clear();
        }
    }

    // It counts on by itself, so it has to hear about a jump.
    pub fn forget(&mut self) {
        self.told = None;
    }

    fn start(&mut self, cx: &mut Context<Self>) {
        if !Controls::IS_SUPPORTED || self.controls.is_some() || self.has_failed {
            return;
        }
        match Controls::start(None, cx.global::<Phone>().folders.cache.join("media-controls")) {
            Ok((controls, mut presses)) => {
                self.controls = Some(controls);
                self.presses = Some(cx.spawn(async move |this, cx| {
                    while let Some(press) = presses.next().await {
                        let passed = this.update(cx, |this, cx| {
                            if let Some(on) = this.source {
                                cx.emit(Pressed { on, press, by_itself: None });
                            }
                        });
                        if passed.is_err() {
                            return;
                        }
                    }
                }));
            }
            Err(error) => {
                log::warn!("the phone doesn't show what plays: {error:#}");
                self.has_failed = true;
            }
        }
    }
}
