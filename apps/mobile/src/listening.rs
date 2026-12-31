use std::mem::replace;
use std::time::{Duration, SystemTime};

use ferristube_media_sys::{Ears, Heard, Press, Watched};
use futures::StreamExt;
use gpui::{Context, EventEmitter, Subscription, Task};

use crate::on_air::{OnAir, Pressed};
use crate::settings::{Background, Settings};

// For so long after a pause, something goes on by itself. Whoever stopped listening earlier has other plans by now, and
// Android may have ended the sound's service.
const GOES_ON_FOR: Duration = Duration::from_secs(10 * 60);
// Until the sound really comes from the headphones. Guessed.
const CONNECTS: Duration = Duration::from_millis(800);
// Whoever only passes zero on the way isn't there any more after this. Guessed.
const PASSES: Duration = Duration::from_millis(1000);

// Why something was paused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    // Also by a button of the headphones or the notification.
    Person,
    // The app went out of sight.
    Left,
    Headphones,
    Volume,
    // Headphones and the volume don't bring it back: another app, the sleep timer, or another device that goes on with it.
    Other,
}

// Headphones have come or gone.
pub struct HeadphonesChanged;

impl EventEmitter<HeadphonesChanged> for OnAir {}

struct Paused {
    why: Why,
    // By the clock on the wall, as all others stand still while a phone sleeps.
    at: SystemTime,
}

// What the person listens with, and what follows from that.
#[derive(Default)]
pub struct Listening {
    ears: Option<Ears>,
    watched: Watched,
    has_headphones: bool,
    is_silent: bool,
    is_playing: bool,
    // Of the pause that is about to come.
    reason: Option<Why>,
    paused: Option<Paused>,
    connecting: Option<Task<()>>,
    fading: Option<Task<()>>,
    _heard: Option<Task<()>>,
    _settings: Option<Subscription>,
}

impl Listening {
    pub fn new(cx: &mut Context<OnAir>) -> Self {
        let (ears, mut heard) = Ears::open();
        let listens = cx.spawn(async move |this, cx| {
            while let Some(heard) = heard.next().await {
                if this.update(cx, |this: &mut OnAir, cx| this.on_heard(heard, cx)).is_err() {
                    return;
                }
            }
        });
        Self {
            ears: Some(ears),
            _heard: Some(listens),
            _settings: Some(cx.observe_global::<Settings>(|this, cx| this.watch_ears(cx))),
            ..Self::default()
        }
    }

    pub fn follow(&mut self, is_playing: bool) {
        let was_playing = replace(&mut self.is_playing, is_playing);
        if is_playing {
            self.reason = None;
            self.paused = None;
        } else if was_playing {
            let why = self.reason.take().unwrap_or(Why::Person);
            self.paused = Some(Paused { why, at: SystemTime::now() });
        }
    }

    // Something else plays from now on, or nothing.
    pub fn forget(&mut self) {
        self.is_playing = false;
        self.reason = None;
        self.paused = None;
    }
}

impl OnAir {
    pub fn has_headphones(&self) -> bool {
        self.listening.has_headphones
    }

    // Why the pause comes that follows now. Without this, it's the person's own.
    pub fn note(&mut self, why: Why) {
        if self.listening.is_playing {
            self.listening.reason = Some(why);
        }
    }

    // Only what is switched on.
    pub fn watch_ears(&mut self, cx: &Context<Self>) {
        let settings = &cx.global::<Settings>().on_phone;
        let headphones = settings.goes_on_with_headphones || settings.plays_in_background == Background::WithHeadphones;
        let wanted = Watched { headphones, volume: settings.pauses_when_silent && self.source.is_some() };
        let before = replace(&mut self.listening.watched, wanted);
        if before == wanted {
            return;
        }
        if !wanted.headphones {
            self.listening.has_headphones = false;
            self.listening.connecting = None;
        }
        if !wanted.volume {
            self.listening.is_silent = false;
            self.listening.fading = None;
        }
        if let Some(Err(error)) = self.listening.ears.as_ref().map(|ears| ears.watch(wanted)) {
            log::warn!("the phone doesn't tell about headphones and the volume: {error:#}");
        }
    }

    fn on_heard(&mut self, heard: Heard, cx: &mut Context<Self>) {
        match heard {
            Heard::HeadphonesLost => self.pause_for(Why::Headphones, cx),
            Heard::Interrupted(true) => self.pause_for(Why::Other, cx),
            Heard::Interrupted(false) => {
                if let Some(on) = self.source {
                    cx.emit(Pressed { on, press: Press::Play, by_itself: Some(Why::Other) });
                }
            }
            Heard::Headphones { are_there, has_come } => {
                if replace(&mut self.listening.has_headphones, are_there) != are_there {
                    cx.emit(HeadphonesChanged);
                }
                if !are_there {
                    self.listening.connecting = None;
                } else if has_come && cx.global::<Settings>().on_phone.goes_on_with_headphones {
                    self.listening.connecting = Some(cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(CONNECTS).await;
                        let _ = this.update(cx, |this, cx| {
                            this.go_on(&[Why::Person, Why::Left, Why::Headphones], cx);
                        });
                    }));
                }
            }
            Heard::Silent(is_silent) => {
                self.listening.is_silent = is_silent;
                if !is_silent {
                    self.listening.fading = None;
                    return self.go_on(&[Why::Volume], cx);
                }
                self.listening.fading = Some(cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(PASSES).await;
                    let _ = this.update(cx, |this, cx| {
                        if this.listening.is_silent && this.listening.is_playing {
                            this.pause_for(Why::Volume, cx);
                        }
                    });
                }));
            }
        }
    }

    fn pause_for(&mut self, why: Why, cx: &mut Context<Self>) {
        self.note(why);
        if let Some(on) = self.source {
            cx.emit(Pressed { on, press: Press::Pause, by_itself: Some(why) });
        }
    }

    fn go_on(&self, after: &[Why], cx: &mut Context<Self>) {
        let (Some(on), Some(paused)) = (self.source, &self.listening.paused) else { return };
        let is_recent = paused.at.elapsed().is_ok_and(|passed| passed < GOES_ON_FOR);
        if is_recent && after.contains(&paused.why) {
            cx.emit(Pressed { on, press: Press::Play, by_itself: Some(paused.why) });
        }
    }
}
