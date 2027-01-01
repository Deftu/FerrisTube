use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::Result;
use ferristube_backend::{Clip, Hdr, Loaded, explain};
use ferristube_gpui_sys::request_present;
use ferristube_innertube::{Refused, Short, ShortLink};
use ferristube_player::Phase;
use ferristube_ui::short::About;
use gpui::{
    AnyWindowHandle, App, Context, Entity, EventEmitter, KeyDownEvent, Pixels, Point, SharedString, Subscription, Task,
    Window,
};
use log::Level;

use super::layout::Frame;
use super::menu::Menu;
use super::panel::Panel;
use super::seek_bar::SeekBar;
use crate::backend::{Backend, unless_offline};
use crate::discord::{Moment, Shareable, Source, show as show_on_discord};
use crate::icons::Icon;
use crate::library::Subscriptions;
use crate::motion::Transition;
use crate::navigation::PageEvent;
use crate::overlay::show as show_in_overlay;
use crate::player::{CaptionKeys, CaptionState, Captioned, Feedback, PlayerView, Warned, audio_wish};
use crate::settings::Settings;
use crate::shortcuts::Shortcut;
use crate::streamer::is_title_covered;

const TICK: Duration = Duration::from_millis(250);
const PROGRESS_TICK: Duration = Duration::from_millis(100);
// A paused Short still has to show the picture it was moved to.
const SETTLE: Duration = Duration::from_secs(3);
const SPEED_STEP: f64 = 0.25;
const LAST_PICTURE: f64 = 0.1;

pub enum ShortEvent {
    Page(PageEvent),
    // The video has loaded, or failed to.
    Loaded,
    Described,
    Toggle(Panel),
    Save(Point<Pixels>),
    // Shorts mode goes on, or off.
    Mode(AnyWindowHandle),
    // YouTube knows that the person doesn't want it, or its channel.
    Dismissed,
}

pub enum Stage {
    Empty,
    Loading { _load: Task<()> },
    Ready,
    // YouTube warns of what is in it, and the person has to agree first.
    Warned(Warned),
    // Asking again doesn't change YouTube's mind when it has refused.
    Failed { message: SharedString, needs_sign_in: bool, is_refused: bool },
}

// What can change on screen by itself. Comparing it avoids redrawing for nothing.
#[derive(Clone, Copy, PartialEq)]
struct Shown {
    phase: Phase,
    has_error: bool,
    has_picture: bool,
}

// One Short with its buttons.
pub struct ShortView {
    pub(super) backend: Backend,
    pub(super) player: Entity<PlayerView>,
    pub link: ShortLink,
    pub(super) about: Option<About>,
    about_load: Option<Task<()>>,
    is_suggested: bool,
    shareable: Option<Shareable>,
    // The person wants to see the title though Streamer mode covers it.
    is_uncovered: bool,
    pub(super) clip: Option<Clip>,
    pub(super) stage: Stage,
    pub(super) is_current: bool,
    // Paused before there was anything to pause.
    is_held_back: bool,
    // Where another device was.
    start: Option<f64>,
    pub(super) menu: Option<Menu>,
    pub(super) feedback: Feedback,
    pub(super) captions: CaptionState,
    // Where the words over its lower part begin.
    pub(super) about_top: Rc<Cell<Option<Pixels>>>,
    // The id of the audio track that was picked by hand.
    pub(super) picked_audio: Option<Arc<str>>,
    pub(super) audio_load: Option<Task<()>>,
    pub(super) seek_bar: SeekBar,
    pub(super) controls: Transition,
    pub(super) is_hovered: bool,
    pub(super) frame: Frame,
    pub(super) is_gliding: bool,
    // The mouse hasn't moved for a while.
    pub(super) is_mouse_still: bool,
    // How far a sheet has come over the lower part, from 0 to 1.
    pub(super) covered: f32,
    shown: Option<Shown>,
    // The progress bar's end in whole pixels, and when it was drawn there.
    drawn: (i32, Instant),
    settle_until: Instant,
    is_frame_scheduled: bool,
    ticker: Option<Task<()>>,
    _subscriptions: [Subscription; 4],
}

impl EventEmitter<ShortEvent> for ShortView {}

impl ShortView {
    pub fn new(
        link: ShortLink,
        about: Option<Short>,
        is_suggested: bool,
        player: Entity<PlayerView>,
        cx: &mut Context<Self>,
    ) -> Self {
        let shareable = about.as_ref().map(|about| Self::shareable(&link, about, is_suggested));
        let subscriptions = [
            cx.observe_global::<Settings>(|this, cx| {
                if let Some(clip) = &this.clip {
                    clip.set_volume(PlayerView::volume(cx));
                }
                cx.notify();
            }),
            cx.observe(&player, |this, player, cx| {
                if let Some(clip) = &this.clip {
                    clip.playback().set_speed(player.read(cx).speed());
                }
                cx.notify();
            }),
            Subscriptions::follow(cx, Self::on_subscribed),
            cx.on_release(|this, cx| {
                let speed = this.player.read(cx).speed();
                if let Some(clip) = &mut this.clip {
                    clip.leave(speed, &this.backend);
                }
            }),
        ];
        let now = Instant::now();
        Self {
            backend: cx.global::<Backend>().clone(),
            player,
            link,
            about: about.map(Into::into),
            about_load: None,
            is_suggested,
            shareable,
            is_uncovered: false,
            clip: None,
            stage: Stage::Empty,
            is_current: false,
            is_held_back: false,
            start: None,
            menu: None,
            feedback: Feedback::default(),
            captions: CaptionState::new(cx.global::<Settings>().captions.look.clone()),
            about_top: Rc::default(),
            picked_audio: None,
            audio_load: None,
            seek_bar: SeekBar::default(),
            controls: Transition::at(0.0),
            is_hovered: false,
            frame: Frame::default(),
            is_gliding: false,
            is_mouse_still: false,
            covered: 0.0,
            shown: None,
            drawn: (0, now),
            settle_until: now,
            is_frame_scheduled: false,
            ticker: None,
            _subscriptions: subscriptions,
        }
    }

    fn shareable(link: &ShortLink, about: &Short, is_suggested: bool) -> Shareable {
        Shareable {
            video_id: link.video_id.clone(),
            title: about.title.text.as_ref().to_owned(),
            channel: about.channel.name.clone(),
            channel_id: about.channel.id.clone(),
            is_named: is_suggested,
        }
    }

    // One from a link can be private or unlisted.
    pub(super) fn is_public(&self) -> bool {
        self.shareable.as_ref().is_some_and(|short| short.is_named)
    }

    pub(super) fn is_title_covered(&self, cx: &App) -> bool {
        !self.is_uncovered && is_title_covered(self.is_public(), cx)
    }

    pub(super) fn uncover_title(&mut self, cx: &mut Context<Self>) {
        self.is_uncovered = true;
        cx.notify();
    }

    // Discord, and OBS.
    fn tell_others(&self, cx: &mut Context<Self>) {
        let is_paused = !self.is_playing();
        let moment = self.clip.as_ref().filter(|_| self.is_current).map(|clip| Moment {
            position: clip.playback().position(),
            speed: self.speed(cx),
            duration: clip.duration(),
        });
        let now = self.shareable.as_ref().zip(moment);
        show_on_discord(Source::Short, now.filter(|_| !is_paused), cx);
        show_in_overlay(Source::Short, now.map(|(video, moment)| (video, moment, is_paused)), cx);
    }

    pub(super) fn is_current(&self) -> bool {
        self.is_current
    }

    pub fn has_settled(&self) -> bool {
        matches!(self.stage, Stage::Ready | Stage::Warned(_) | Stage::Failed { .. })
    }

    // `rows` counts across, because that names an upright video's quality.
    pub fn load(&mut self, rows: u32, hdr: Hdr, cx: &mut Context<Self>) {
        self.load_about(cx);
        if matches!(
            self.stage,
            Stage::Loading { .. } | Stage::Ready | Stage::Warned(_) | Stage::Failed { is_refused: true, .. }
        ) {
            return;
        }
        let (youtube, link) = (self.backend.youtube.clone(), self.link.clone());
        let rows = cx.global::<Settings>().playback.quality.unwrap_or(rows);
        let (audio, av1) = (audio_wish(None, cx), cx.global::<Settings>().playback.av1);
        let load = self.backend.run(async move { Loaded::load_short(&youtube, &link, rows, hdr, av1, &audio).await });
        let load = cx.spawn(async move |this, cx| {
            let loaded = load.await;
            let _ = this.update(cx, |this, cx| this.receive(loaded, cx));
        });
        self.stage = Stage::Loading { _load: load };
        cx.notify();
    }

    fn receive(&mut self, loaded: Result<Loaded>, cx: &mut Context<Self>) {
        let speed = self.speed(cx);
        let clip = loaded.and_then(|loaded| Clip::open(&loaded, PlayerView::volume(cx), speed, &self.backend));
        match clip {
            Ok(clip) => {
                self.clip = Some(clip);
                self.stage = Stage::Ready;
                if self.is_current {
                    self.begin(cx);
                }
            }
            Err(error) => {
                self.stage = if let Some(warned) = Warned::read(&error) {
                    Stage::Warned(warned)
                } else {
                    let (message, needs_sign_in) = explain(&error, self.backend.youtube.account().is_signed_in());
                    Stage::Failed { message, needs_sign_in, is_refused: error.is::<Refused>() }
                };
            }
        }
        cx.emit(ShortEvent::Loaded);
        self.wake(cx);
    }

    fn load_about(&mut self, cx: &mut Context<Self>) {
        if self.about.is_none() && self.about_load.is_none() {
            self.reload_about(cx);
        }
    }

    pub fn reload_about(&mut self, cx: &mut Context<Self>) {
        let (youtube, link) = (self.backend.youtube.clone(), self.link.clone());
        let short = self.backend.run(async move { youtube.short(&link).await });
        self.about_load = Some(cx.spawn(async move |this, cx| {
            let short = short.await;
            let _ = this.update(cx, |this, cx| {
                this.about_load = None;
                match short {
                    Ok(short) => {
                        this.shareable = Some(Self::shareable(&this.link, &short, this.is_suggested));
                        this.about = Some(short.into());
                        cx.emit(ShortEvent::Described);
                    }
                    Err(error) => {
                        log::log!(unless_offline(&error, Level::Error), "the Short's details didn't load: {error:#}")
                    }
                }
                cx.notify();
            });
        }));
    }

    pub fn retry(&mut self, cx: &mut Context<Self>) {
        // Its stream never came, which something in the request that isn't ours can be to blame for.
        if self.clip.as_ref().is_some_and(|clip| clip.playback().stats().shown == 0) {
            self.backend.youtube.leave_out_additions(&self.link.video_id);
        }
        self.unload(cx);
        self.load(self.frame.rows, self.frame.hdr, cx);
    }

    // From now on it plays.
    pub fn enter(&mut self, cx: &mut Context<Self>) {
        self.is_current = true;
        self.is_held_back = false;
        self.begin(cx);
        self.wake(cx);
    }

    fn begin(&mut self, cx: &mut Context<Self>) {
        let Some(clip) = &mut self.clip else { return };
        clip.enter();
        if let Some(start) = self.start.take() {
            clip.playback().seek(start);
        }
        if !self.is_held_back {
            clip.playback().play();
        }
        self.start_captions(cx);
    }

    // The person has read the warning.
    pub(super) fn agree(&mut self, cx: &mut Context<Self>) {
        self.backend.youtube.agree_to_warning(&self.link.video_id);
        self.is_held_back = false;
        self.retry(cx);
    }

    pub fn leave(&mut self, cx: &mut Context<Self>) {
        self.is_current = false;
        self.is_uncovered = false;
        self.tell_others(cx);
        self.is_hovered = false;
        self.menu = None;
        self.seek_bar = SeekBar::default();
        self.captions.clear();
        let speed = self.speed(cx);
        if let Some(clip) = &mut self.clip {
            clip.leave(speed, &self.backend);
        }
        cx.notify();
    }

    // Ready to be shown again, from its start.
    pub fn rewind(&mut self, cx: &mut Context<Self>) {
        if let Some(clip) = &self.clip {
            clip.playback().seek(0.0);
            self.wake(cx);
        }
    }

    // Keeps only what costs nothing.
    pub fn unload(&mut self, cx: &mut Context<Self>) {
        let speed = self.speed(cx);
        if let Some(mut clip) = self.clip.take() {
            clip.leave(speed, &self.backend);
        }
        if self.is_current {
            self.tell_others(cx);
        }
        self.stage = Stage::Empty;
        self.shown = None;
        self.captions.clear();
        self.picked_audio = None;
        self.audio_load = None;
        cx.notify();
    }

    pub(super) fn speed(&self, cx: &Context<Self>) -> f64 {
        self.player.read(cx).speed()
    }

    pub(super) fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.player.read(cx).focus.clone(), cx);
    }

    // Also while it loads, or waits for a drag on the progress bar.
    pub(super) fn is_playing(&self) -> bool {
        self.seek_bar.resumes()
            || match &self.clip {
                Some(clip) => clip.playback().status().phase != Phase::Paused,
                None => !self.is_held_back,
            }
    }

    pub(super) fn set_playing(&mut self, is_playing: bool, cx: &mut Context<Self>) {
        match &mut self.clip {
            Some(clip) if is_playing && self.is_current => clip.play(),
            Some(clip) if is_playing => clip.playback().play(),
            Some(clip) => clip.playback().pause(),
            None => self.is_held_back = !is_playing,
        }
        self.wake(cx);
    }

    pub(super) fn hand_over(&mut self, cx: &mut Context<Self>) {
        let speed = self.speed(cx);
        match &mut self.clip {
            Some(clip) => clip.leave(speed, &self.backend),
            None => self.is_held_back = true,
        }
        self.wake(cx);
    }

    pub(super) fn toggle_playing(&mut self, cx: &mut Context<Self>) {
        let is_playing = self.is_playing();
        self.feedback.show(if is_playing { Icon::Pause } else { Icon::Play }, None);
        self.set_playing(!is_playing, cx);
    }

    pub(super) fn start_at(&mut self, position: f64, cx: &mut Context<Self>) {
        if self.clip.is_some() {
            self.seek(position, cx);
        } else {
            self.start = Some(position);
        }
    }

    pub fn seek(&mut self, position: f64, cx: &mut Context<Self>) {
        let Some(clip) = &self.clip else { return };
        // The very end starts it over, and a paused Short stays paused.
        let end = if self.is_playing() { clip.duration() } else { (clip.duration() - LAST_PICTURE).max(0.0) };
        clip.playback().seek(position.clamp(0.0, end));
        self.wake(cx);
    }

    // Like in the player, it goes further when it's fast.
    fn jump_by(&mut self, seconds: f64, cx: &mut Context<Self>) {
        let Some(clip) = &self.clip else { return };
        let position = clip.playback().position();
        self.feedback.jump(seconds > 0.0, seconds.abs() as u32, seconds < 0.0 && position <= -seconds);
        self.seek(position + seconds * self.speed(cx), cx);
    }

    fn step_speed(&mut self, step: f64, cx: &mut Context<Self>) {
        let speed = (self.speed(cx) + step).clamp(SPEED_STEP, 2.0);
        self.player.update(cx, |player, cx| player.set_speed(speed, cx));
        let icon = if step > 0.0 { Icon::FastForward } else { Icon::Rewind };
        self.feedback.show(icon, Some(format!("{speed}x").into()));
        cx.notify();
    }

    fn toggle_mute(&mut self, cx: &mut Context<Self>) {
        self.player.update(cx, |player, cx| player.toggle_mute(cx));
        let (icon, percent) = match PlayerView::is_silent(cx) {
            true => (Icon::VolumeOff, 0),
            false => (Icon::VolumeHigh, PlayerView::percent(cx)),
        };
        self.feedback.show(icon, Some(format!("{percent}%").into()));
        cx.notify();
    }

    // Returns false for keys that it doesn't use.
    pub fn on_key(&mut self, shortcut: Shortcut, event: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        if self.on_caption_key(shortcut, event.is_held, cx) {
            return true;
        }
        match shortcut {
            Shortcut::Close if self.close_menu(cx) => {}
            Shortcut::PlayPause if event.is_held => {}
            Shortcut::PlayPause => self.toggle_playing(cx),
            Shortcut::Mute if !event.is_held => self.toggle_mute(cx),
            Shortcut::Back5 => self.jump_by(-5.0, cx),
            Shortcut::Forward5 => self.jump_by(5.0, cx),
            Shortcut::Back10 => self.jump_by(-10.0, cx),
            Shortcut::Forward10 => self.jump_by(10.0, cx),
            Shortcut::Slower => self.step_speed(-SPEED_STEP, cx),
            Shortcut::Faster => self.step_speed(SPEED_STEP, cx),
            Shortcut::Part => match (event.keystroke.key.parse::<u8>(), &self.clip) {
                (Ok(digit), Some(clip)) => self.seek(clip.duration() * f64::from(digit) / 10.0, cx),
                _ => return false,
            },
            _ => return false,
        }
        true
    }

    // Keeps the picture and the progress bar up to date until nothing changes any more.
    pub(super) fn wake(&mut self, cx: &mut Context<Self>) {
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
        if Instant::now() <= self.settle_until {
            return false;
        }
        let Some(clip) = &self.clip else { return true };
        let status = clip.playback().status();
        status.phase == Phase::Paused && (status.error.is_some() || !clip.playback().is_picture_pending())
    }

    fn tick(&mut self, cx: &mut Context<Self>) -> bool {
        if self.is_current && !self.seek_bar.is_dragged() {
            let speed = self.speed(cx);
            if let Some(clip) = &mut self.clip {
                clip.report(speed, &self.backend);
            }
            self.tell_others(cx);
        }
        self.advance(cx);
        let is_idle = self.is_idle();
        if is_idle {
            self.ticker = None;
        }
        !is_idle
    }

    fn advance(&mut self, cx: &mut Context<Self>) {
        let speed = self.speed(cx);
        let Some(clip) = &mut self.clip else { return };
        let status = clip.playback().status();
        if self.is_current && status.phase == Phase::Ended && !self.seek_bar.is_dragged() {
            clip.start_over(speed, &self.backend);
        }
        let shown = Shown {
            phase: if status.phase == Phase::Ended { Phase::Playing } else { status.phase },
            has_error: status.error.is_some(),
            has_picture: clip.has_picture(),
        };
        let end = (self.played() * self.frame.width) as i32;
        let has_moved = end != self.drawn.0 && self.drawn.1.elapsed() >= PROGRESS_TICK;
        if has_moved || self.shown != Some(shown) {
            self.shown = Some(shown);
            self.drawn = (end, Instant::now());
            cx.notify();
        }
    }

    fn on_frame(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.is_frame_scheduled = false;
        let Some(clip) = &self.clip else { return };
        if clip.playback().poll() {
            request_present(window);
        }
        self.pass_captions(clip.playback().position(), cx);
        self.advance(cx);
        self.schedule_frame(window, cx);
    }

    pub(super) fn schedule_frame(&mut self, window: &Window, cx: &Context<Self>) {
        if self.is_frame_scheduled || self.clip.is_none() || self.is_idle() {
            return;
        }
        self.is_frame_scheduled = true;
        let rest = self.clip.as_ref().map_or(Duration::ZERO, |clip| clip.playback().rest());
        let this = cx.weak_entity();
        window.on_refresh_after(rest, move |window, cx| {
            let _ = this.update(cx, |this, cx| this.on_frame(window, cx));
        });
    }

    pub fn close_menu(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(menu) = self.menu.as_mut().filter(|menu| menu.presence.is_shown()) else { return false };
        menu.presence.set(false);
        cx.notify();
        true
    }

    pub(super) fn tell(&self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        cx.emit(ShortEvent::Page(PageEvent::Notice(text.into())));
    }
}
