mod ad;
mod controls;
mod gestures;
mod page;
mod place;
mod small;
mod system;
mod times;

use std::mem::take;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::Result;
use ferristube_backend::{AdBreak, AudioWish, Backend, Hdr, Loaded, Rows, Screen as Picture, explain, normalization};
use ferristube_gpui_sys::{request_present, shows_hdr};
use ferristube_innertube::{AudioTaste, Av1, PlayState, Player as Found, Reports};
use ferristube_player::{Options, Phase, Status};
use ferristube_ui::motion::Transition;
use gpui::{Context, EventEmitter, SharedString, Subscription, Task, Window};

use self::place::{Place, Screen};
use self::system::System;
use self::times::Times;
use crate::touch::Finger;
use crate::video::Video;
use crate::video_row::ASPECT;

const TICK: Duration = Duration::from_millis(250);
const CONTROLS_STAY: Duration = Duration::from_secs(3);
// A paused video still has to show the frame it was moved to.
const SETTLE: Duration = Duration::from_secs(3);

pub enum PlayerEvent {
    // It grew, shrank or went away, which decides what the back button does.
    Moved,
}

enum Stage {
    Loading,
    Ad,
    Video,
    Failed(SharedString),
}

struct Content {
    found: Found,
    screen: Arc<Picture>,
    reports: Reports,
}

// What a tick can change on screen. Comparing it avoids redrawing for nothing.
#[derive(Clone, Copy, PartialEq)]
struct Shown {
    phase: Option<Phase>,
    second: u64,
    has_error: bool,
    are_controls_up: bool,
}

// One video, from the moment it was picked until it's closed.
pub struct Player {
    backend: Backend,
    video: Option<Rc<Video>>,
    start: f64,
    stage: Stage,
    content: Option<Content>,
    ads: AdBreak,
    // Paused before there was anything to pause.
    is_held_back: bool,
    // Playing when it was put aside or when the app went to the background.
    goes_on: bool,
    is_visible: bool,
    hdr: Hdr,
    rows: u32,
    place: Place,
    page: Finger,
    small: Finger,
    bar: Finger,
    // Where the finger on the progress bar is, in the video's own time.
    sought: Option<f64>,
    // Where it came down.
    bar_start: f64,
    press: Option<Task<()>>,
    controls: Transition,
    controls_until: Option<Instant>,
    times: Times,
    system: System,
    shown: Option<Shown>,
    settle_until: Instant,
    is_frame_scheduled: bool,
    load: Option<Task<()>>,
    ticker: Option<Task<()>>,
    _visibility: Subscription,
    _release: Subscription,
}

impl EventEmitter<PlayerEvent> for Player {}

impl Player {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let visibility = cx.observe_window_visibility(window, |this, visibility, _, cx| {
            this.on_visible(visibility.is_visible(), cx);
        });
        Self {
            backend: cx.global::<Backend>().clone(),
            video: None,
            start: 0.0,
            stage: Stage::Loading,
            content: None,
            ads: AdBreak::default(),
            is_held_back: false,
            goes_on: false,
            is_visible: true,
            hdr: Hdr::default(),
            rows: 720,
            place: Place::new(),
            page: Finger::default(),
            small: Finger::default(),
            bar: Finger::default(),
            sought: None,
            bar_start: 0.0,
            press: None,
            controls: Transition::at(0.0),
            controls_until: None,
            times: Times::default(),
            system: System::default(),
            shown: None,
            settle_until: Instant::now(),
            is_frame_scheduled: false,
            load: None,
            ticker: None,
            _visibility: visibility,
            _release: cx.on_release(|this, _| this.stop()),
        }
    }

    pub fn open(&mut self, video: Rc<Video>, start: f64, window: &Window, cx: &mut Context<Self>) {
        let is_there = self.video.is_some() && !self.place.is_gone();
        let is_same = is_there && self.video.as_ref().is_some_and(|open| open.id == video.id);
        self.place.open(is_there, cx);
        if is_same && !matches!(self.stage, Stage::Failed(_)) {
            self.resume(cx);
        } else {
            let is_shown = shows_hdr(window);
            self.hdr = Hdr::new(is_shown, is_shown);
            let width = window.viewport_size().width.min(window.viewport_size().height);
            #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a screen isn't that wide")]
            let rows = (f32::from(width) / ASPECT * window.scale_factor()).round() as u32;
            self.rows = rows;
            self.video = Some(video);
            self.start = start;
            self.load(cx);
        }
        cx.emit(PlayerEvent::Moved);
        cx.notify();
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        let Some(video) = self.video.clone() else { return };
        self.stop();
        self.stage = Stage::Loading;
        self.controls = Transition::at(0.0);
        self.controls_until = None;
        let (youtube, id, rows, hdr) = (self.backend.youtube.clone(), video.id.clone(), self.rows, self.hdr);
        let audio = AudioWish { taste: AudioTaste { stable_volume: true, voice_boost: false }, ..AudioWish::default() };
        let load = self
            .backend
            .run(async move { Loaded::load(&youtube, &id, Rows::Shown(rows), hdr, Av1::Auto, &audio).await });
        self.load = Some(cx.spawn(async move |this, cx| {
            let loaded = load.await;
            let _ = this.update(cx, |this, cx| {
                if let Err(error) = loaded.and_then(|loaded| this.begin(loaded, cx)) {
                    let (message, _) = explain(&error, this.backend.youtube.account().is_signed_in());
                    this.stage = Stage::Failed(message);
                }
                this.wake(cx);
            });
        }));
        self.wake(cx);
    }

    fn begin(&mut self, loaded: Loaded, cx: &mut Context<Self>) -> Result<()> {
        let start = if self.start > 0.0 { self.start } else { loaded.player.left_at.unwrap_or(0.0) };
        let options = Options {
            start,
            playing: loaded.player.ads.is_empty() && !self.is_held_back,
            gain: normalization(loaded.audio.loudness_db),
            speed: 1.0,
        };
        let screen = loaded.open(&self.backend, &options, None)?;
        self.ads = AdBreak::new(loaded.player.ads.clone());
        // A link from another app comes without a title.
        if let Some(video) = self.video.as_mut().filter(|video| video.title.is_empty()) {
            Rc::make_mut(video).title = loaded.player.title.clone().into();
        }
        self.content = Some(Content { reports: Reports::new(&loaded.player), found: loaded.player, screen });
        self.next_ad(cx);
        Ok(())
    }

    // Ends what plays, and keeps where the player is.
    fn stop(&mut self) {
        if let Some(mut content) = self.content.take() {
            // The window's last picture can keep the playback alive.
            content.screen.playback.stop();
            if let Some(report) = content.reports.finish() {
                let youtube = self.backend.youtube.clone();
                self.backend.finish(async move { youtube.report(report).await });
            }
        }
        self.ads.stop();
        self.ads = AdBreak::default();
        self.load = None;
        self.is_held_back = false;
        self.goes_on = false;
        self.sought = None;
        self.shown = None;
        self.times = Times::default();
    }

    pub fn close(&mut self, cx: &mut Context<Self>) {
        self.stop();
        self.system.clear();
        self.place.close(cx);
        cx.emit(PlayerEvent::Moved);
        cx.notify();
    }

    pub fn is_whole(&self) -> bool {
        self.video.is_some() && !self.place.is_gone() && self.place.is_whole()
    }

    // For the back gesture, from 0 to 1.
    pub fn lean(&mut self, share: f32, cx: &mut Context<Self>) {
        self.place.lean(share);
        cx.notify();
    }

    pub fn shrink(&mut self, cx: &mut Context<Self>) {
        self.set_whole(false, cx);
    }

    pub fn grow(&mut self, cx: &mut Context<Self>) {
        self.set_whole(true, cx);
    }

    fn set_whole(&mut self, is_whole: bool, cx: &mut Context<Self>) {
        self.place.show(is_whole, cx);
        self.controls_until = None;
        cx.emit(PlayerEvent::Moved);
        cx.notify();
    }

    fn screen(&self) -> Option<&Arc<Picture>> {
        match self.stage {
            Stage::Ad => self.ads.current.as_ref()?.screen.as_ref(),
            Stage::Video => self.content.as_ref().map(|content| &content.screen),
            Stage::Loading | Stage::Failed(_) => None,
        }
    }

    // The video's own picture stays until an ad has one.
    fn picture(&self) -> Option<&Arc<Picture>> {
        self.screen().or(self.content.as_ref().map(|content| &content.screen))
    }

    fn status(&self) -> Option<Status> {
        self.screen().map(|screen| screen.playback.status())
    }

    fn is_playing(&self) -> bool {
        self.status().is_some_and(|status| matches!(status.phase, Phase::Playing | Phase::Buffering))
    }

    fn is_live(&self) -> bool {
        self.content.as_ref().is_some_and(|content| content.found.live.is_some())
    }

    fn duration(&self) -> f64 {
        let known = self.content.as_ref().map_or(0.0, |content| content.found.duration);
        self.status().map(|status| status.duration).filter(|duration| *duration > 0.0).unwrap_or(known)
    }

    fn set_playing(&mut self, is_playing: bool, cx: &mut Context<Self>) {
        self.goes_on = false;
        self.is_held_back = !is_playing;
        let Some((screen, phase)) = self.screen().map(|screen| (screen.clone(), screen.playback.status().phase)) else {
            cx.notify();
            return;
        };
        match (is_playing, phase) {
            (true, Phase::Ended) if !matches!(self.stage, Stage::Ad) => {
                screen.playback.seek(0.0);
                screen.playback.play();
            }
            (true, _) => screen.playback.play(),
            (false, _) => screen.playback.pause(),
        }
        self.wake(cx);
    }

    fn toggle(&mut self, cx: &mut Context<Self>) {
        let is_playing = if self.screen().is_some() { self.is_playing() } else { !self.is_held_back };
        self.set_playing(!is_playing, cx);
        self.show_controls(cx);
    }

    fn seek(&mut self, position: f64, cx: &mut Context<Self>) {
        if let (Stage::Video, Some(content)) = (&self.stage, &self.content) {
            content.screen.playback.seek(position.clamp(0.0, self.duration().max(0.0)));
            self.system.forget();
            self.wake(cx);
        }
    }

    // Until the person comes back.
    fn rest(&mut self, cx: &mut Context<Self>) {
        let is_playing = self.is_playing() || (self.screen().is_none() && !self.is_held_back);
        if self.video.is_some() && is_playing && !self.place.is_gone() {
            self.set_playing(false, cx);
            self.goes_on = true;
        }
    }

    fn resume(&mut self, cx: &mut Context<Self>) {
        if take(&mut self.goes_on) {
            self.set_playing(true, cx);
        }
    }

    fn on_visible(&mut self, is_visible: bool, cx: &mut Context<Self>) {
        // The window may never bring the frame it was asked for before.
        self.is_frame_scheduled = false;
        self.is_visible = is_visible;
        if is_visible {
            // Like on YouTube, it waits for the person to go on.
            self.goes_on = false;
            cx.notify();
        } else {
            self.rest(cx);
        }
    }

    // Keeps the picture and the controls up to date until nothing changes any more.
    fn wake(&mut self, cx: &mut Context<Self>) {
        self.settle_until = Instant::now() + SETTLE;
        if self.ticker.is_none() {
            self.ticker = Some(cx.spawn(async move |this, cx| {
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
        if Instant::now() <= self.settle_until || matches!(self.stage, Stage::Ad) {
            return false;
        }
        match (self.screen(), self.status()) {
            (Some(screen), Some(status)) => {
                let is_loading = status.error.is_none() && screen.playback.is_picture_pending();
                matches!(status.phase, Phase::Paused | Phase::Ended) && !is_loading
            }
            _ => true,
        }
    }

    fn tick(&mut self, cx: &mut Context<Self>) -> bool {
        let status = self.status();
        if matches!(self.stage, Stage::Ad) {
            self.tick_ad(status.as_ref(), cx);
        } else if let Some(status) = &status {
            self.report(status);
        }
        self.tell_system(cx);
        #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "no video is that long")]
        let shown = Shown {
            phase: status.as_ref().map(|status| status.phase),
            second: status.as_ref().map_or(0, |status| status.position.max(0.0) as u64),
            has_error: status.is_some_and(|status| status.error.is_some()),
            are_controls_up: self.are_controls_up(),
        };
        if self.shown != Some(shown) {
            self.shown = Some(shown);
            self.tell_time();
            cx.notify();
        }
        let is_idle = self.is_idle();
        if is_idle {
            self.ticker = None;
        }
        !is_idle
    }

    fn report(&mut self, status: &Status) {
        let state = match status.phase {
            Phase::Playing => PlayState::Playing,
            Phase::Ended => PlayState::Ended,
            Phase::Paused | Phase::Buffering => PlayState::Paused,
        };
        let Some(content) = &mut self.content else { return };
        for report in content.reports.update(status.position, 1.0, state) {
            let youtube = self.backend.youtube.clone();
            self.backend.forget(async move { youtube.report(report).await });
        }
    }

    // Shows new pictures without drawing any view again.
    fn schedule_frame(&mut self, window: &Window, cx: &Context<Self>) {
        if self.is_frame_scheduled || self.is_idle() {
            return;
        }
        let Some(rest) = self.screen().map(|screen| screen.playback.rest()) else { return };
        self.is_frame_scheduled = true;
        let this = cx.weak_entity();
        window.on_refresh_after(rest, move |window, cx| {
            let _ = this.update(cx, |this, cx| {
                this.is_frame_scheduled = false;
                if this.screen().is_some_and(|screen| screen.playback.poll()) {
                    request_present(window);
                }
                this.schedule_frame(window, cx);
            });
        });
    }

    fn are_controls_up(&self) -> bool {
        self.sought.is_some() || self.controls_until.is_some_and(|until| Instant::now() < until || !self.is_playing())
    }

    fn show_controls(&mut self, cx: &mut Context<Self>) {
        self.controls_until = Some(Instant::now() + CONTROLS_STAY);
        cx.notify();
    }

    fn space(window: &Window) -> Screen {
        Screen { size: window.viewport_size(), safe: window.insets().safe_area }
    }
}
