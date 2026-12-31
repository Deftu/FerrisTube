use std::sync::Arc;
use std::time::Duration;

use anyhow::Error;
use ferristube_innertube::{Av1, Refused, ShortLink};
use ferristube_link::{Phase, Playback};
use ferristube_player::Options;
use gpui::{Context, EventEmitter, SharedString, Task};

use crate::audio_wish::AudioWish;
use crate::backend::Backend;
use crate::hdr::Hdr;
use crate::quality::Rows;
use crate::screen::{Loaded, Screen, normalization};
use crate::trouble::explain;

// So far ahead of the other device the video waits here, in seconds of waiting. Loading takes longer at first, so the
// first aim is further away.
const FIRST_LEAD: f64 = 0.5;
const NEXT_LEAD: f64 = 0.4;
const MOST_AIMS: u8 = 4;
const TICK: Duration = Duration::from_millis(15);
// What the person doesn't notice if they hear it twice, and what is quicker than another jump.
const REPEATED: f64 = 0.3;
// So late may this device be when it says that it's ready, as the other one still plays on for a moment.
const LATE: f64 = 0.15;
// Rounding, and what the two devices know wrong about each other.
const LOST: f64 = 0.04;
// A video that is over soon has nothing to go on with.
const BEFORE_END: f64 = 1.0;

// How it would load if the person had opened it here.
pub struct Wish {
    pub rows: Rows,
    pub hdr: Hdr,
    pub av1: Av1,
    pub audio: AudioWish,
    pub volume: f32,
}

// What plays elsewhere gets ready here, without a sound and without being seen. It waits a little ahead of the other
// device, and says so as soon as that one gets there. So all that is left to do then is to play.
pub struct Ahead {
    there: Playback,
    loaded: Option<Loaded>,
    screen: Option<Arc<Screen>>,
    aim: f64,
    aims: u8,
    is_ready: bool,
    // Belongs to the player here, which has the video open already.
    is_borrowed: bool,
    // Where the player here was, until it goes on with this.
    before: Option<f64>,
    task: Option<Task<()>>,
}

pub enum AheadEvent {
    // The other device may stop now. It's also said when nothing could be got ready.
    Ready,
    // YouTube doesn't let it play here, and says why. The other device has to go on.
    Refused(SharedString),
}

impl EventEmitter<AheadEvent> for Ahead {}

// A video that is open, but doesn't play yet.
pub struct Prepared {
    pub loaded: Loaded,
    pub screen: Option<Arc<Screen>>,
}

impl Ahead {
    pub fn load(there: Playback, wish: Wish, backend: &Backend, cx: &mut Context<Self>) -> Self {
        let (youtube, id) = (backend.youtube.clone(), there.video.id);
        let is_signed_in = youtube.account().is_signed_in();
        if there.video.is_short {
            return Self::ask(there, backend, cx);
        }
        let Wish { rows, hdr, av1, audio, volume } = wish;
        let load = backend.run(async move { Loaded::load(&youtube, id.as_str(), rows, hdr, av1, &audio).await });
        let backend = backend.clone();
        let task = cx.spawn(async move |this, cx| {
            let loaded = load.await;
            let _ = this.update(cx, |this: &mut Self, cx| match loaded {
                Ok(loaded) => this.open(loaded, volume, &backend, cx),
                Err(error) => this.on_trouble(&error, is_signed_in, cx),
            });
        });
        Self::new(there, None, Some(task))
    }

    // A Short opens quickly, so it's only asked whether YouTube lets it play here.
    fn ask(there: Playback, backend: &Backend, cx: &Context<Self>) -> Self {
        let youtube = backend.youtube.clone();
        let is_signed_in = youtube.account().is_signed_in();
        let link = ShortLink::from_id(there.video.id.as_str());
        let answer = backend.run(async move { youtube.short_player(&link).await });
        let task = cx.spawn(async move |this, cx| {
            let answer = answer.await;
            let _ = this.update(cx, |this: &mut Self, cx| match answer {
                Ok(_) => this.say_ready(cx),
                Err(error) => this.on_trouble(&error, is_signed_in, cx),
            });
        });
        Self::new(there, None, Some(task))
    }

    fn on_trouble(&mut self, error: &Error, is_signed_in: bool, cx: &mut Context<Self>) {
        if error.is::<Refused>() {
            self.is_ready = true;
            cx.emit(AheadEvent::Refused(explain(error, is_signed_in).0));
        } else {
            // The player here says why, once it's asked to play it.
            log::warn!("a video from another device didn't load ahead: {error:#}");
            self.say_ready(cx);
        }
    }

    // The player here already has it, and is paused.
    pub fn beside(there: Playback, screen: Arc<Screen>, cx: &mut Context<Self>) -> Self {
        // A live stream only has to go on.
        if there.length.is_none() {
            let mut this = Self::new(there, None, None);
            this.is_borrowed = true;
            this.wait(cx);
            return this;
        }
        let before = screen.playback.position();
        let mut this = Self::new(there, Some(screen), None);
        this.before = Some(before);
        this.is_borrowed = true;
        this.aim_at(NEXT_LEAD);
        this.wait(cx);
        this
    }

    fn new(there: Playback, screen: Option<Arc<Screen>>, task: Option<Task<()>>) -> Self {
        Self { there, loaded: None, screen, aim: 0.0, aims: 0, is_ready: false, is_borrowed: false, before: None, task }
    }

    // Whether there's anything to go on with that takes time to get ready, or that YouTube could refuse. A video that's
    // over only shows its end.
    pub fn is_worth_it(there: &Playback) -> bool {
        there.phase != Phase::Ended
    }

    pub fn is_for(&self, playback: &Playback) -> bool {
        self.there.video == playback.video
    }

    // What the other device says about the same video by now.
    pub fn follow(&mut self, there: &Playback) {
        self.there = there.clone();
    }

    fn open(&mut self, loaded: Loaded, volume: f32, backend: &Backend, cx: &mut Context<Self>) {
        // A live stream begins where it is by then.
        if !loaded.player.is_live() {
            self.aim = self.aim_from(FIRST_LEAD);
            let options = Options {
                start: self.aim,
                playing: false,
                gain: volume * normalization(loaded.audio.loudness_db),
                speed: f64::from(self.there.speed),
            };
            match loaded.open(backend, &options, None) {
                Ok(screen) => {
                    screen.playback.prepare_unseen();
                    self.screen = Some(screen);
                }
                Err(error) => log::warn!("a video from another device didn't open ahead: {error:#}"),
            }
        }
        self.loaded = Some(loaded);
        self.wait(cx);
    }

    fn position_there(&self) -> f64 {
        self.there.position_now().as_secs_f64()
    }

    fn aim_from(&self, lead: f64) -> f64 {
        let position = self.position_there();
        if self.there.phase != Phase::Playing {
            return position;
        }
        let end = self.there.length.map_or(f64::MAX, |length| length.as_secs_f64() - BEFORE_END);
        (position + lead * f64::from(self.there.speed)).min(end.max(position))
    }

    fn aim_at(&mut self, lead: f64) {
        self.aim = self.aim_from(lead);
        self.aims += 1;
        if let Some(screen) = &self.screen {
            screen.playback.seek(self.aim);
        }
    }

    fn wait(&mut self, cx: &Context<Self>) {
        self.task = Some(cx.spawn(async move |this, cx| {
            loop {
                let wait = this.update(cx, Self::step).ok().flatten();
                let Some(wait) = wait else { return };
                cx.background_executor().timer(wait).await;
            }
        }));
    }

    // Returns how long to wait until the next one, or nothing once it's over.
    fn step(&mut self, cx: &mut Context<Self>) -> Option<Duration> {
        let Some(screen) = self.screen.as_ref().filter(|_| !self.is_ready) else {
            self.say_ready(cx);
            return None;
        };
        let playback = &screen.playback;
        playback.poll();
        if playback.status().error.is_some() {
            self.say_ready(cx);
            return None;
        }
        if !playback.is_ready() || playback.is_picture_pending() {
            return Some(TICK);
        }
        let is_moving = self.there.phase == Phase::Playing;
        let left = self.aim - self.position_there();
        let is_missed = if is_moving { left < -LATE } else { left.abs() > LOST };
        if is_missed && self.aims < MOST_AIMS {
            self.aim_at(NEXT_LEAD);
            return Some(TICK);
        }
        if is_moving && left > 0.0 {
            let wait = Duration::try_from_secs_f64(left / f64::from(self.there.speed)).unwrap_or(TICK);
            // It may stop or jump meanwhile.
            return Some(wait.min(TICK));
        }
        self.say_ready(cx);
        None
    }

    fn say_ready(&mut self, cx: &mut Context<Self>) {
        if !self.is_ready {
            self.is_ready = true;
            cx.emit(AheadEvent::Ready);
        }
    }

    // The other device has stopped where `playback` says. Nothing if there's nothing to take, or it's another video.
    pub fn take(&mut self, playback: &Playback) -> Option<Prepared> {
        self.task = None;
        if self.is_for(playback) {
            self.before = None;
        }
        if self.is_borrowed || !self.is_for(playback) {
            return None;
        }
        let loaded = self.loaded.take()?;
        let screen = self.screen.take();
        if let Some(screen) = &screen {
            catch_up(screen, playback);
        }
        Some(Prepared { loaded, screen })
    }
}

impl Drop for Ahead {
    fn drop(&mut self) {
        let Some(screen) = &self.screen else { return };
        match self.before {
            Some(before) => screen.playback.seek(before),
            None if self.is_borrowed => {}
            // The window's last picture can keep the playback alive.
            None => screen.playback.stop(),
        }
    }
}

// Goes to where the other device stopped, unless it waits close enough before that.
pub fn catch_up(screen: &Screen, playback: &Playback) {
    let (here, there) = (screen.playback.position(), playback.position.as_secs_f64());
    if !(-LOST..=REPEATED).contains(&(there - here)) {
        screen.playback.seek(there);
    }
}
