use std::cell::Cell;
use std::mem::take;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::Error;
use ferristube_backend::{AudioWish, Backend, Clip, DislikeCount, Hdr, Loaded, Qualities, explain, unless_offline};
use ferristube_gpui_sys::request_present;
use ferristube_innertube::{Av1, LikeStatus, Refused, Short as Found, ShortLink};
use ferristube_player::Phase;
use ferristube_ui::captions::{CaptionState, Captioned};
use ferristube_ui::motion::Transition;
use ferristube_ui::short::About;
use gpui::prelude::*;
use gpui::{
    App, Context, Entity, EventEmitter, ImageSource, Pixels, SharedString, Subscription, Task, WeakEntity, Window,
};
use log::Level;

use super::overlay::PATIENCE;
use super::panel::Panel;
use super::seek_bar::Seeking;
use crate::connection::Connection;
use crate::destination::PageEvent;
use crate::player::caption_state;
use crate::rating::count_dislikes;
use crate::settings::Settings;
use crate::subscribe_button::{Shape, SubscribeButton};
use crate::touch::Finger;

const TICK: Duration = Duration::from_millis(250);
const PROGRESS_TICK: Duration = Duration::from_millis(100);
// A paused Short still has to show the picture it was moved to.
const SETTLE: Duration = Duration::from_secs(3);
// Whoever only passes by doesn't tell another service about it.
const STAYED: Duration = Duration::from_millis(600);
const LAST_PICTURE: f64 = 0.1;
const FAST: f64 = 2.0;
const AGREE: &str = "I understand and wish to proceed";

pub enum ShortEvent {
    Page(PageEvent),
    // The video can be opened now, or never will be.
    Loaded,
    Described,
    Open(Panel),
    // The phone counts on from another place.
    Jumped,
    // YouTube knows that the person doesn't want it, or its channel.
    Dismissed,
}

pub enum Trouble {
    Failed { message: SharedString, needs_sign_in: bool },
    // YouTube warns of what is in it, and the person has to agree first.
    Warned { reason: SharedString, detail: Option<SharedString>, agree: SharedString },
}

// How all Shorts play, as the page has it.
#[derive(Clone, Copy)]
pub struct Manner {
    // Counted across, because that names an upright video's quality.
    pub rows: u32,
    pub hdr: Hdr,
    pub speed: f64,
}

// What can change on screen by itself. Comparing it avoids redrawing for nothing.
#[derive(Clone, Copy, PartialEq)]
struct Shown {
    phase: Phase,
    has_error: bool,
    has_picture: bool,
    is_waiting: bool,
}

// One Short. Everything about it loads ahead, but it only decodes while it has a clip.
pub struct Short {
    pub(super) backend: Backend,
    pub(super) manner: Rc<Cell<Manner>>,
    pub link: ShortLink,
    pub id: SharedString,
    pub(super) poster: ImageSource,
    pub(super) about: Option<About>,
    about_load: Option<Task<()>>,
    pub(super) subscribe: Option<(Entity<SubscribeButton>, Subscription)>,
    pub(super) dislikes: Option<DislikeCount>,
    votes: Option<Task<()>>,
    pub(super) loaded: Option<Loaded>,
    // The most that the connection allowed when it was loaded or changed last.
    pub(super) limit: Option<u32>,
    // Whether the person picked the quality by hand, which wins.
    pub(super) is_picked: bool,
    // What is loaded has another quality than its video.
    pub(super) is_outdated: bool,
    load: Option<Task<()>>,
    pub(super) clip: Option<Clip>,
    pub(super) qualities: Option<Qualities>,
    pub(super) trouble: Option<Trouble>,
    is_current: bool,
    // Paused before there was anything to pause.
    is_held_back: bool,
    // Where the next clip begins.
    start: f64,
    // Where a computer has stopped it, and whether it played there. It counts once this is the current one.
    goes_on: Option<(f64, bool)>,
    // From the first picture on, the poster isn't needed.
    pub(super) has_picture: bool,
    waits_since: Option<Instant>,
    // Whether it played before it went faster under a finger.
    fast: Option<bool>,
    pub(super) seeking: Option<Seeking>,
    pub(super) bar: Finger,
    pub(super) captions: CaptionState,
    pub(super) about_top: Rc<Cell<Option<Pixels>>>,
    // The id of the audio track that was picked by hand.
    pub(super) picked_audio: Option<Arc<str>>,
    pub(super) audio_load: Option<Task<()>>,
    // The sign in the middle of a paused one.
    pub(super) mark: Transition,
    // How much of it a sheet covers, from 0 to 1.
    pub(super) covered: f32,
    shown: Option<Shown>,
    // The progress bar's end in whole pixels, and when it was drawn there.
    drawn: (i32, Instant),
    pub(super) width: Pixels,
    // Where it begins.
    pub(super) left: Pixels,
    settle_until: Instant,
    is_frame_scheduled: bool,
    ticker: Option<Task<()>>,
    _release: Subscription,
}

impl EventEmitter<ShortEvent> for Short {}

impl Short {
    pub fn new(link: ShortLink, about: Option<Found>, manner: Rc<Cell<Manner>>, cx: &mut Context<Self>) -> Self {
        // The first picture of the video, which nobody sees being replaced.
        let poster = link.thumbnail.clone();
        let poster = poster.unwrap_or_else(|| format!("https://i.ytimg.com/vi/{}/frame0.jpg", link.video_id));
        let release = cx.on_release(|this, _| {
            let speed = this.speed();
            if let Some(clip) = &mut this.clip {
                clip.leave(speed, &this.backend);
            }
        });
        let now = Instant::now();
        let mut this = Self {
            backend: cx.global::<Backend>().clone(),
            manner,
            id: link.video_id.clone().into(),
            link,
            poster: poster.into(),
            about: None,
            about_load: None,
            subscribe: None,
            dislikes: None,
            votes: None,
            loaded: None,
            limit: None,
            is_picked: false,
            is_outdated: false,
            load: None,
            clip: None,
            qualities: None,
            trouble: None,
            is_current: false,
            is_held_back: false,
            start: 0.0,
            goes_on: None,
            has_picture: false,
            waits_since: None,
            fast: None,
            seeking: None,
            bar: Finger::default(),
            captions: caption_state(cx),
            about_top: Rc::default(),
            picked_audio: None,
            audio_load: None,
            mark: Transition::at(0.0),
            covered: 0.0,
            shown: None,
            drawn: (0, now),
            width: Pixels::ZERO,
            left: Pixels::ZERO,
            settle_until: now,
            is_frame_scheduled: false,
            ticker: None,
            _release: release,
        };
        if let Some(about) = about {
            this.describe(about, cx);
        }
        this
    }

    // Everything but the video itself, which costs little.
    pub fn prepare(&mut self, cx: &mut Context<Self>) {
        self.load_about(cx);
        if self.loaded.is_some() || self.load.is_some() || self.trouble.is_some() {
            return;
        }
        let (youtube, link, manner) = (self.backend.youtube.clone(), self.link.clone(), self.manner.get());
        let audio = self.audio_wish(cx);
        self.limit = Connection::limit(cx);
        let rows = self.rows();
        let load = self
            .backend
            .run(async move { Loaded::load_short(&youtube, &link, rows, manner.hdr, Av1::Auto, &audio).await });
        self.load = Some(cx.spawn(async move |this, cx| {
            let loaded = load.await;
            let _ = this.update(cx, |this, cx| {
                this.load = None;
                match loaded {
                    Ok(loaded) => this.loaded = Some(loaded),
                    Err(error) => this.fail(&error),
                }
                cx.emit(ShortEvent::Loaded);
                this.wake(cx);
            });
        }));
    }

    // Lets go of what is loaded, for another quality. Returns whether there was something.
    pub(super) fn unload(&mut self) -> bool {
        let is_loading = self.load.take().is_some();
        self.loaded.take().is_some() || is_loading
    }

    fn fail(&mut self, error: &Error) {
        let warned = error.downcast_ref::<Refused>().and_then(|refused| Some((refused, refused.warning.as_ref()?)));
        self.trouble = Some(match warned {
            Some((refused, warning)) => Trouble::Warned {
                reason: refused.reason.clone().into(),
                detail: warning.detail.clone().map(Into::into),
                agree: warning.agree.clone().map_or_else(|| AGREE.into(), Into::into),
            },
            None => {
                let (message, needs_sign_in) = explain(error, self.is_signed_in());
                Trouble::Failed { message, needs_sign_in }
            }
        });
    }

    pub fn is_prepared(&self) -> bool {
        self.loaded.is_some() || self.trouble.is_some()
    }

    fn load_about(&mut self, cx: &mut Context<Self>) {
        if self.about.is_some() || self.about_load.is_some() {
            return;
        }
        let (youtube, link) = (self.backend.youtube.clone(), self.link.clone());
        let short = self.backend.run(async move { youtube.short(&link).await });
        self.about_load = Some(cx.spawn(async move |this, cx| {
            let short = short.await;
            let _ = this.update(cx, |this, cx| {
                this.about_load = None;
                match short {
                    Ok(short) => this.describe(short, cx),
                    Err(error) => {
                        log::log!(unless_offline(&error, Level::Error), "the Short's details didn't load: {error:#}")
                    }
                }
                cx.notify();
            });
        }));
    }

    fn describe(&mut self, short: Found, cx: &mut Context<Self>) {
        let bell = short.channel.bell.clone();
        let about = About::from(short);
        self.subscribe = (!about.channel_id.is_empty()).then(|| {
            let (id, name, is_on) = (about.channel_id.clone(), about.channel_name.clone(), about.is_subscribed);
            let button = cx.new(|cx| SubscribeButton::new(id, name, is_on, bell, Shape::OnVideo, cx));
            let events = cx.subscribe(&button, |_, _, event: &PageEvent, cx| cx.emit(ShortEvent::Page(event.clone())));
            (button, events)
        });
        self.about = Some(about);
        self.count_your_dislike();
        cx.emit(ShortEvent::Described);
    }

    // From now on it decodes. The one after the current one stops again after its first few pictures.
    pub fn open(&mut self, cx: &mut Context<Self>) {
        let Some(loaded) = self.loaded.as_ref().filter(|_| self.clip.is_none() && self.trouble.is_none()) else {
            return;
        };
        match Clip::open(loaded, 1.0, self.speed(), &self.backend) {
            Ok(clip) => {
                if self.start > 0.0 {
                    clip.playback().seek(self.start);
                }
                let offered = self.manner.get().hdr.offered(&clip.player);
                let mut qualities = Qualities::new(loaded.video.clone(), offered);
                // The menu shows that it isn't as sharp as the screen.
                qualities.shown.choice = self.is_limited().then(|| loaded.video.label.clone());
                self.qualities = Some(qualities);
                self.clip = Some(clip);
                self.begin(cx);
            }
            Err(error) => self.fail(&error),
        }
        self.wake(cx);
    }

    // Keeps only what costs nothing, and where it was.
    pub fn close(&mut self, cx: &mut Context<Self>) {
        let speed = self.speed();
        let Some(mut clip) = self.clip.take() else { return };
        self.start = if self.is_current { clip.playback().position() } else { 0.0 };
        clip.leave(speed, &self.backend);
        self.qualities = None;
        self.is_picked = false;
        if take(&mut self.is_outdated) {
            self.loaded = None;
        }
        self.has_picture = false;
        self.shown = None;
        self.waits_since = None;
        self.captions.clear();
        self.picked_audio = None;
        self.audio_load = None;
        cx.notify();
    }

    // From now on it plays.
    pub fn enter(&mut self, cx: &mut Context<Self>) {
        self.is_current = true;
        let (start, is_playing) = self.goes_on.take().unwrap_or((0.0, true));
        self.is_held_back = !is_playing;
        self.start = start;
        if let Some(clip) = self.clip.as_ref().filter(|_| start > 0.0) {
            clip.playback().seek(start);
        }
        self.begin(cx);
        self.load_votes(cx);
        self.wake(cx);
    }

    fn begin(&mut self, cx: &mut Context<Self>) {
        let Some(clip) = self.clip.as_mut().filter(|_| self.is_current) else { return };
        clip.enter();
        if !self.is_held_back {
            clip.playback().play();
        }
        self.start_captions(cx);
    }

    pub fn leave(&mut self, cx: &mut Context<Self>) {
        self.end_fast(cx);
        self.is_current = false;
        self.start = 0.0;
        self.votes = None;
        self.seeking = None;
        self.captions.clear();
        let speed = self.speed();
        if let Some(clip) = &mut self.clip {
            clip.leave(speed, &self.backend);
        }
        cx.notify();
    }

    // Another device goes on with it. If it's played here again, that's a new view.
    pub fn end_view(&mut self, cx: &mut Context<Self>) {
        self.end_fast(cx);
        self.is_held_back = true;
        let speed = self.speed();
        if let Some(clip) = &mut self.clip {
            clip.leave(speed, &self.backend);
        }
        self.wake(cx);
    }

    pub fn go_on_at(&mut self, position: f64, is_playing: bool, cx: &mut Context<Self>) {
        if self.is_current {
            self.seek(position, cx);
            self.set_playing(is_playing, cx);
        } else {
            self.goes_on = Some((position, is_playing));
        }
    }

    // Ready to be shown again, from its start.
    pub fn rewind(&mut self, cx: &mut Context<Self>) {
        if let Some(clip) = self.clip.as_ref().filter(|clip| clip.playback().position() > 0.0) {
            clip.playback().seek(0.0);
            self.wake(cx);
        }
    }

    pub fn try_again(&mut self, cx: &mut Context<Self>) {
        // Its stream never came, which something in the request that isn't ours can be to blame for.
        if self.clip.as_ref().is_some_and(|clip| clip.playback().stats().shown == 0) {
            self.backend.youtube.leave_out_additions(&self.link.video_id);
        }
        self.close(cx);
        self.trouble = None;
        self.loaded = None;
        self.is_held_back = false;
        self.prepare(cx);
        cx.notify();
    }

    // The person has read the warning.
    pub(super) fn agree(&mut self, cx: &mut Context<Self>) {
        self.backend.youtube.agree_to_warning(&self.link.video_id);
        self.try_again(cx);
    }

    fn load_votes(&mut self, cx: &Context<Self>) {
        if self.dislikes.is_some() {
            return;
        }
        self.votes = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(STAYED).await;
            let Ok(Some(votes)) = this.update(cx, |this, cx| count_dislikes(&this.id, cx)) else {
                return;
            };
            let dislikes = votes.await;
            let _ = this.update(cx, |this, cx| {
                this.dislikes = dislikes;
                this.count_your_dislike();
                cx.notify();
            });
        }));
    }

    pub(super) fn count_your_dislike(&mut self) {
        let is_yours = self.about.as_ref().is_some_and(|about| about.like_status == LikeStatus::Disliked);
        self.dislikes = self.dislikes.take().map(|count| count.with_yours(is_yours));
    }

    pub(super) fn is_signed_in(&self) -> bool {
        self.backend.youtube.account().is_signed_in()
    }

    pub(super) fn audio_wish(&self, cx: &App) -> AudioWish {
        AudioWish {
            taste: cx.global::<Settings>().taste(),
            prefers_original: cx.global::<Settings>().playback.prefers_original_audio,
            track: self.picked_audio.clone(),
        }
    }

    pub fn is_current(&self) -> bool {
        self.is_current
    }

    pub fn speed(&self) -> f64 {
        if self.fast.is_some() { FAST } else { self.manner.get().speed }
    }

    pub(super) fn follow_speed(&self) {
        if let Some(clip) = &self.clip {
            clip.playback().set_speed(self.speed());
        }
    }

    // Also while it loads, or waits for a finger on the progress bar.
    pub fn is_playing(&self) -> bool {
        self.seeking.as_ref().is_some_and(|seeking| seeking.resumes)
            || match &self.clip {
                Some(clip) => clip.playback().status().phase != Phase::Paused,
                None => !self.is_held_back,
            }
    }

    pub fn set_playing(&mut self, is_playing: bool, cx: &mut Context<Self>) {
        self.is_held_back = !is_playing;
        match &mut self.clip {
            Some(clip) if is_playing => clip.play(),
            Some(clip) => clip.playback().pause(),
            None => {}
        }
        self.wake(cx);
    }

    pub fn toggle(&mut self, cx: &mut Context<Self>) {
        if self.trouble.is_none() {
            self.set_playing(!self.is_playing(), cx);
        }
    }

    pub fn is_fast(&self) -> bool {
        self.fast.is_some()
    }

    pub fn go_fast(&mut self, cx: &mut Context<Self>) {
        let Some(clip) = self.clip.as_ref().filter(|_| self.is_current && self.fast.is_none()) else { return };
        self.fast = Some(clip.playback().status().phase != Phase::Paused);
        clip.playback().play();
        self.follow_speed();
        cx.emit(ShortEvent::Jumped);
        self.wake(cx);
    }

    // Returns true if it went faster, and the finger is used up.
    pub fn end_fast(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(was_playing) = self.fast.take() else { return false };
        self.follow_speed();
        if let Some(clip) = self.clip.as_ref().filter(|_| !was_playing) {
            clip.playback().pause();
        }
        cx.emit(ShortEvent::Jumped);
        self.wake(cx);
        true
    }

    pub fn duration(&self) -> f64 {
        self.clip.as_ref().map_or(0.0, Clip::duration)
    }

    pub fn position(&self) -> f64 {
        self.clip.as_ref().map_or(self.start, |clip| clip.playback().position())
    }

    pub fn seek(&mut self, position: f64, cx: &mut Context<Self>) {
        let Some(clip) = &self.clip else { return };
        // The very end starts it over, and a paused Short stays paused.
        let end = if self.is_playing() { clip.duration() } else { (clip.duration() - LAST_PICTURE).max(0.0) };
        clip.playback().seek(position.clamp(0.0, end));
        cx.emit(ShortEvent::Jumped);
        self.wake(cx);
    }

    // The window may never bring the frame that it was asked for before it was out of sight.
    pub fn show_again(&mut self, cx: &mut Context<Self>) {
        self.is_frame_scheduled = false;
        cx.notify();
    }

    pub(super) fn is_waiting(&self) -> bool {
        self.shown.is_some_and(|shown| shown.is_waiting)
    }

    // Keeps the picture and the progress bar up to date until nothing changes any more.
    pub(super) fn wake(&mut self, cx: &mut Context<Self>) {
        self.settle_until = Instant::now() + SETTLE;
        if self.ticker.is_none() {
            self.ticker = Some(cx.spawn(async move |this: WeakEntity<Self>, cx| {
                loop {
                    cx.background_executor().timer(TICK).await;
                    if !this.update(cx, Self::tick).unwrap_or(false) {
                        break;
                    }
                }
            }));
        }
        cx.notify();
    }

    fn is_idle(&self) -> bool {
        if Instant::now() <= self.settle_until || (self.is_current && self.load.is_some()) {
            return false;
        }
        let Some(clip) = &self.clip else { return true };
        let status = clip.playback().status();
        status.phase == Phase::Paused && (status.error.is_some() || !clip.playback().is_picture_pending())
    }

    fn tick(&mut self, cx: &mut Context<Self>) -> bool {
        let speed = self.speed();
        if let Some(clip) = &mut self.clip {
            if self.is_current && self.seeking.is_none() {
                clip.report(speed, &self.backend);
            } else if !self.is_current {
                // Its first picture is there before it comes into sight.
                clip.playback().poll();
            }
        }
        self.settle_quality(cx);
        self.advance(cx);
        let is_idle = self.is_idle();
        if is_idle {
            self.ticker = None;
        }
        !is_idle
    }

    fn advance(&mut self, cx: &mut Context<Self>) {
        let speed = self.speed();
        let is_loading = self.is_current && self.clip.is_none() && self.trouble.is_none();
        let status = self.clip.as_ref().map(|clip| clip.playback().status());
        let phase = status.as_ref().map_or(Phase::Paused, |status| status.phase);
        if self.is_current
            && phase == Phase::Ended
            && self.seeking.is_none()
            && let Some(clip) = &mut self.clip
        {
            clip.start_over(speed, &self.backend);
            cx.emit(ShortEvent::Jumped);
        }
        self.has_picture |= self.clip.as_ref().is_some_and(Clip::has_picture);
        if is_loading || phase == Phase::Buffering {
            self.waits_since.get_or_insert_with(Instant::now);
        } else {
            self.waits_since = None;
        }
        let shown = Shown {
            phase: if phase == Phase::Ended { Phase::Playing } else { phase },
            has_error: status.is_some_and(|status| status.error.is_some()),
            has_picture: self.has_picture,
            // A short wait, as after each jump, passes without a sign.
            is_waiting: self.waits_since.is_some_and(|since| since.elapsed() >= PATIENCE),
        };
        #[expect(clippy::cast_possible_truncation, reason = "no screen is that wide")]
        let end = (self.played() * f32::from(self.width)) as i32;
        let has_moved = end != self.drawn.0 && self.drawn.1.elapsed() >= PROGRESS_TICK;
        if has_moved || self.shown != Some(shown) {
            self.shown = Some(shown);
            self.drawn = (end, Instant::now());
            cx.notify();
        }
    }

    // Shows new pictures without drawing any view again.
    pub(super) fn schedule_frame(&mut self, window: &Window, cx: &Context<Self>) {
        if self.is_frame_scheduled || self.clip.is_none() || self.is_idle() {
            return;
        }
        self.is_frame_scheduled = true;
        let rest = self.clip.as_ref().map_or(Duration::ZERO, |clip| clip.playback().rest());
        let this = cx.weak_entity();
        window.on_refresh_after(rest, move |window, cx| {
            let _ = this.update(cx, |this, cx| {
                this.is_frame_scheduled = false;
                let Some(clip) = &this.clip else { return };
                if clip.playback().poll() {
                    request_present(window);
                }
                this.pass_captions(clip.playback().position(), cx);
                this.advance(cx);
                this.schedule_frame(window, cx);
            });
        });
    }

    pub(super) fn say(&self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        cx.emit(ShortEvent::Page(PageEvent::Say(text.into())));
    }
}
