use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::Result;
use ferristube_backend::{Loaded, Screen, normalization};
use ferristube_gpui_sys::{paint_video, request_present};
use ferristube_player::{Options, Phase, Status};
use gpui::prelude::*;
use gpui::{
    Bounds, Context, Corners, Direction, Div, FontWeight, KeyDownEvent, Pixels, SharedString, Size, Subscription, Task,
    Window, canvas, div, fill, linear_color_stop, linear_gradient, px, relative, rgb, rgba,
};
use log::Level;

use super::CardHover;
use crate::backend::{Backend, unless_offline};
use crate::card_margin::Margin;
use crate::card_state::CardState;
use crate::cards::{RADIUS, focus_ring};
use crate::form::reachable;
use crate::icons::Icon;
use crate::motion::{APPEAR, HIDE_CONTROLS, SHOW_CONTROLS, Transition, VANISH};
use crate::player::{Layout, PlayerView, button, clock, picture_in, pill};
use crate::settings::Settings;
use crate::slider::{Slide, slide_area};
use crate::theme::{BRAND, BRAND_END, Theme, black, white};

const ROWS: u32 = 360;
const BACKDROP: f32 = 0.3;
const STEP: f64 = 5.0;
// The addresses in an answer end after a few hours.
const FRESH: Duration = Duration::from_secs(3600);
// Without the mouse moving.
const CONTROLS_STAY: Duration = Duration::from_secs(3);
const REST: Duration = Duration::from_secs(30);
const BAR_ROOM: f32 = 16.0;
const BAR: f32 = 4.0;
const KNOB: f32 = 12.0;
const ABOVE_BUTTONS: f32 = 3.0;
const BELOW_CONTROLS: f32 = 8.0;

// Plays the video at the top of a channel's page on its card.
pub struct TrailerPlayer {
    pub video_id: SharedString,
    card: Rc<CardState>,
    stage: Stage,
    loaded: Option<(Rc<Loaded>, Instant)>,
    started: Instant,
    // YouTube has only just sent the addresses.
    is_new: bool,
    has_played: bool,
    // Where it goes on after the card was out of sight.
    position: f64,
    is_paused: bool,
    is_muted: bool,
    controls: Transition,
    moved_at: Option<Instant>,
    // Where the mouse holds the progress line, and whether the video plays on after that.
    drag: Option<(f32, bool)>,
    // The whole second that the time shows.
    second: i64,
    time: SharedString,
    // The window's count of finished frames when some of the card was in sight last.
    seen_at: u64,
    is_frame_scheduled: bool,
    // Whether the page was drawn since the video's first picture came. It draws the thumbnail before.
    has_picture: bool,
    // Lets go of a video that waits on a page nobody looks at.
    rest: Option<Task<()>>,
    visibility: Option<Subscription>,
    _player: Subscription,
}

enum Stage {
    // Until the card is in sight.
    Waiting,
    Loading(#[expect(dead_code, reason = "dropping it ends the request")] Task<()>),
    Playing(Arc<Screen>),
    // Can't start right away, or not without an ad. The card is a link to the video then.
    Unfit,
}

impl Drop for TrailerPlayer {
    // The window's last picture can keep the playback alive.
    fn drop(&mut self) {
        self.stop();
    }
}

impl TrailerPlayer {
    pub fn new(video_id: SharedString, card: Rc<CardState>, cx: &mut Context<Self>) -> Self {
        let player = CardHover::player(cx);
        let subscription = cx.observe(&player, |this, player, cx| {
            if player.read(cx).is_running() && !this.is_paused {
                this.pause(cx);
            }
        });
        Self {
            video_id,
            card,
            stage: Stage::Waiting,
            loaded: None,
            started: Instant::now(),
            is_new: false,
            has_played: false,
            position: 0.0,
            is_paused: !cx.global::<Settings>().plays_on_hover || cx.reduce_motion() || player.read(cx).is_running(),
            is_muted: true,
            controls: Transition::at(0.0),
            moved_at: None,
            drag: None,
            second: -1,
            time: SharedString::default(),
            seen_at: 0,
            is_frame_scheduled: false,
            has_picture: false,
            rest: None,
            visibility: None,
            _player: subscription,
        }
    }

    pub fn is_unfit(&self) -> bool {
        matches!(self.stage, Stage::Unfit)
    }

    fn screen(&self) -> Option<&Arc<Screen>> {
        match &self.stage {
            Stage::Playing(screen) => Some(screen),
            _ => None,
        }
    }

    fn stop(&mut self) {
        if let Stage::Playing(screen) = &self.stage {
            self.position = screen.playback.position();
            screen.playback.stop();
            self.stage = Stage::Waiting;
            self.has_picture = false;
            self.is_new = false;
        }
    }

    fn start(&mut self, cx: &mut Context<Self>) {
        self.loaded.take_if(|(_, since)| since.elapsed() >= FRESH);
        if let Some((loaded, _)) = &self.loaded {
            return self.open(&loaded.clone(), cx);
        }
        let backend = cx.global::<Backend>().clone();
        let (youtube, id) = (backend.youtube.clone(), self.video_id.clone());
        let load = backend.run(async move { Loaded::load_preview(&youtube, &id, ROWS).await });
        let asked = Instant::now();
        self.stage = Stage::Loading(cx.spawn(async move |this, cx| {
            let loaded = load.await;
            let _ = this.update(cx, |this, cx| this.receive(loaded, asked, cx));
        }));
    }

    fn receive(&mut self, loaded: Result<Option<Loaded>>, asked: Instant, cx: &mut Context<Self>) {
        match loaded {
            Ok(Some(loaded)) => {
                self.loaded = Some((Rc::new(loaded), Instant::now()));
                self.is_new = true;
                self.stage = Stage::Waiting;
            }
            Ok(None) => self.stage = Stage::Unfit,
            Err(error) => {
                log::log!(unless_offline(&error, Level::Warn), "the trailer didn't load: {error:#}");
                CardHover::report_failure(&self.video_id, &error, asked, cx);
                self.stage = Stage::Unfit;
            }
        }
        cx.notify();
    }

    fn open(&mut self, loaded: &Loaded, cx: &mut Context<Self>) {
        let options =
            Options { start: self.position, playing: !self.is_paused, gain: self.gain(loaded, cx), speed: 1.0 };
        (self.started, self.has_played) = (Instant::now(), false);
        self.stage = match loaded.open(cx.global::<Backend>(), &options, None) {
            Ok(screen) => Stage::Playing(screen),
            Err(error) => {
                log::warn!("the trailer didn't start: {error:#}");
                Stage::Unfit
            }
        };
    }

    fn gain(&self, loaded: &Loaded, cx: &Context<Self>) -> f32 {
        let volume = if self.is_muted { 0.0 } else { PlayerView::percent(cx) as f32 / 100.0 };
        volume * normalization(loaded.audio.loudness_db)
    }

    fn pause(&mut self, cx: &mut Context<Self>) {
        self.is_paused = true;
        if let Some(screen) = self.screen() {
            screen.playback.pause();
        }
        cx.notify();
    }

    fn play(&mut self, cx: &mut Context<Self>) {
        // Only one of the two plays.
        let player = CardHover::player(cx);
        if player.read(cx).is_playing() {
            player.update(cx, |player, cx| player.pause(cx));
        }
        self.is_paused = false;
        if let Some(screen) = self.screen() {
            if screen.playback.status().phase == Phase::Ended {
                screen.playback.seek(0.0);
            }
            screen.playback.play();
        }
        cx.notify();
    }

    fn toggle(&mut self, cx: &mut Context<Self>) {
        let has_ended = self.screen().is_some_and(|screen| screen.playback.status().phase == Phase::Ended);
        if self.is_paused || has_ended { self.play(cx) } else { self.pause(cx) }
    }

    fn toggle_sound(&mut self, cx: &mut Context<Self>) {
        self.is_muted = !self.is_muted;
        if let (Some(screen), Some((loaded, _))) = (self.screen(), &self.loaded) {
            screen.playback.set_gain(self.gain(loaded, cx));
        }
        cx.notify();
    }

    fn duration(&self) -> f64 {
        let known = self.screen().map_or(0.0, |screen| screen.playback.status().duration);
        let expected = || self.loaded.as_ref().map_or(0.0, |(loaded, _)| loaded.player.duration);
        if known > 0.0 { known } else { expected() }
    }

    fn on_key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let step = match event.keystroke.key.as_str() {
            "left" => -STEP,
            "right" => STEP,
            _ => return,
        };
        let Some(screen) = self.screen().filter(|_| !event.keystroke.modifiers.modified()) else { return };
        let to = (screen.playback.position() + step).clamp(0.0, self.duration().max(0.0));
        screen.playback.seek(to);
        cx.stop_propagation();
        cx.notify();
    }

    fn on_slide(&mut self, slide: Slide, cx: &mut Context<Self>) {
        let Some(screen) = self.screen().cloned() else { return };
        let duration = self.duration();
        match slide {
            Slide::Hover(_) | Slide::Leave => return,
            Slide::Start(at) => {
                self.drag = Some((at, !self.is_paused));
                screen.playback.pause();
            }
            Slide::Move(at) => {
                if let Some((held, _)) = &mut self.drag {
                    *held = at;
                }
            }
            Slide::End(at) => {
                let Some((_, plays_on)) = self.drag.take() else { return };
                screen.playback.seek(f64::from(at) * duration);
                if plays_on {
                    screen.playback.play();
                }
            }
        }
        cx.notify();
    }

    fn wants_controls(&self, window: &Window, cx: &Context<Self>) -> bool {
        let is_reached = window.last_input_was_keyboard() && self.card.focus(cx).contains_focused(window, cx);
        let is_moving = self.moved_at.is_some_and(|moved| moved.elapsed() < CONTROLS_STAY);
        self.drag.is_some()
            || is_reached
            || is_moving
            || self.screen().is_some_and(|screen| {
                let phase = screen.playback.status().phase;
                self.is_paused || phase == Phase::Ended
            })
    }

    // Asks for the next frame for as long as something can change.
    fn follow(&mut self, window: &Window, cx: &Context<Self>) {
        let Stage::Playing(screen) = &self.stage else { return };
        let is_waiting = self.is_paused || screen.playback.status().phase == Phase::Ended;
        let is_still = is_waiting && self.drag.is_none() && !screen.playback.is_picture_pending();
        if self.is_frame_scheduled {
            return;
        }
        if is_still && !self.controls.is_running() && self.moved_at.is_none() {
            return self.wait(window, cx);
        }
        self.rest = None;
        self.is_frame_scheduled = true;
        let this = cx.weak_entity();
        window.on_next_refresh(move |window, cx| {
            let _ = this.update(cx, |this, cx| this.on_frame(window, cx));
        });
    }

    fn wait(&mut self, window: &Window, cx: &Context<Self>) {
        if self.rest.is_some() {
            return;
        }
        self.rest = Some(cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(REST).await;
                let is_over = this.update_in(cx, |this, window, _| {
                    let is_seen = this.is_seen(window);
                    if !is_seen {
                        this.stop();
                    }
                    !is_seen
                });
                if is_over.unwrap_or(true) {
                    return;
                }
            }
        }));
    }

    fn is_seen(&self, window: &Window) -> bool {
        self.seen_at + 1 == window.draw_count()
    }

    fn on_frame(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.is_frame_scheduled = false;
        let Stage::Playing(screen) = &self.stage else { return };
        let status = screen.playback.status();
        if let Some(error) = &status.error {
            log::warn!("the trailer stopped: {error}");
            let is_new = self.is_new;
            self.stop();
            if is_new {
                CardHover::report_break(&self.video_id, error, self.has_played, self.started, cx);
                self.stage = Stage::Unfit;
            } else {
                // Addresses end, and they're only good for the network that they were asked for from.
                self.loaded = None;
            }
            return cx.notify();
        }
        if !self.has_played && status.position > self.position + 1.0 {
            self.has_played = true;
            if let Some((loaded, _)) = &self.loaded {
                CardHover::report_played(loaded.player.answered_at, cx);
            }
        }
        // It's scrolled away, or the page is another one.
        if !self.is_seen(window) {
            self.moved_at = None;
            return self.stop();
        }
        if screen.playback.poll() {
            request_present(window);
        }
        if !self.has_picture && screen.playback.stats().width > 0 {
            self.has_picture = true;
            cx.notify();
        }
        if self.moved_at.is_some_and(|moved| moved.elapsed() >= CONTROLS_STAY) {
            self.moved_at = None;
        }
        let shown = if self.wants_controls(window, cx) { 1.0 } else { 0.0 };
        let has_ended = status.phase == Phase::Ended;
        let has_moved = self.second != status.position as i64 && self.controls.target() > 0.0;
        if shown != self.controls.target() || self.controls.is_running() || has_moved && !has_ended {
            cx.notify();
        }
        self.follow(window, cx);
    }

    // What isn't seen doesn't have to play.
    fn follow_visibility(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.visibility.get_or_insert_with(|| {
            cx.observe_window_visibility(window, |this, visibility, _, cx| {
                if !visibility.is_visible() {
                    this.stop();
                }
                cx.notify();
            })
        });
    }

    fn time(&mut self, position: f64, duration: f64) -> SharedString {
        let second = position as i64;
        if self.second != second || self.time.is_empty() {
            self.second = second;
            self.time = format!(" / {}", clock(duration)).into();
        }
        self.time.clone()
    }

    fn render_controls(&mut self, status: &Status, cx: &Context<Self>) -> Div {
        let layout = Layout { backdrop: black(BACKDROP), text: 14.0, ..Layout::new(Size::default(), false) };
        let duration = self.duration();
        let held = self.drag.map(|(at, _)| f64::from(at) * duration);
        let position = held.unwrap_or(status.position).min(duration.max(0.0));
        let share = |time: f64| if duration > 0.0 { (time / duration).clamp(0.0, 1.0) as f32 } else { 0.0 };
        let (played, buffered) = (share(position), share(status.buffered));
        let layer = |width: f32| div().absolute().left_0().top_0().h_full().rounded_full().w(relative(width));
        let this = cx.weak_entity();
        let bar = div()
            .relative()
            .h(px(BAR_ROOM))
            .mb(px(ABOVE_BUTTONS))
            .flex()
            .items_center()
            .cursor_pointer()
            .child(
                div()
                    .relative()
                    .w_full()
                    .h(px(BAR))
                    .rounded_full()
                    .bg(rgba(0x28282899))
                    .child(layer(buffered.max(played)).bg(white(0.4)))
                    .child(layer(played).bg(linear_gradient(
                        90.0,
                        linear_color_stop(rgb(BRAND), 0.8),
                        linear_color_stop(rgb(BRAND_END), 1.0),
                    ))),
            )
            .child(
                div()
                    .absolute()
                    .left(relative(played))
                    .ml(px(-KNOB / 2.0))
                    .top(px((BAR_ROOM - KNOB) / 2.0))
                    .size(px(KNOB))
                    .rounded_full()
                    .bg(rgb(BRAND_END)),
            )
            .child(slide_area(self.drag.is_some(), false, move |slide, _, cx| {
                let _ = this.update(cx, |this, cx| this.on_slide(slide, cx));
            }));
        let (icon, label) = match (status.phase == Phase::Ended, self.is_paused) {
            (true, _) => (Icon::Replay, "Replay"),
            (_, true) => (Icon::Play, "Play"),
            _ => (Icon::Pause, "Pause"),
        };
        let play = button("play", icon, label, &layout).on_click(cx.listener(|this, _, _, cx| {
            cx.stop_propagation();
            this.toggle(cx);
        }));
        let (icon, label) = if self.is_muted { (Icon::VolumeOff, "Unmute") } else { (Icon::VolumeHigh, "Mute") };
        let sound = reachable(button("sound", icon, label, &layout), rgb(0xffffff))
            .rounded_full()
            .aria_label(label)
            .on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.toggle_sound(cx);
            }));
        let total = self.time(position, duration);
        let time = pill("trailer-time", &layout)
            .px_4()
            .text_size(px(layout.text))
            .text_color(white(1.0))
            .child(div().font_weight(FontWeight::MEDIUM).child(clock(position)))
            .child(total);
        div().absolute().left(px(layout.side)).right(px(layout.side)).bottom(px(BELOW_CONTROLS)).child(bar).child(
            div()
                .flex()
                .gap_2()
                .child(pill("play-pill", &layout).child(play))
                .child(pill("sound-pill", &layout).child(sound))
                .child(time),
        )
    }
}

impl Render for TrailerPlayer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.follow_visibility(window, cx);
        if matches!(self.stage, Stage::Waiting) && !self.is_paused && window.is_visible() {
            if CardHover::is_resting(cx) {
                self.stage = Stage::Unfit;
            } else {
                self.start(cx);
            }
        }
        self.follow(window, cx);
        let wants_controls = self.wants_controls(window, cx);
        let (to, time, curve) =
            if wants_controls { (1.0, SHOW_CONTROLS, APPEAR) } else { (0.0, HIDE_CONTROLS, VANISH) };
        self.controls.go(to, time, curve);
        let focus = self.card.focus(cx).clone();
        let screen = self.screen().cloned();
        let (this, shown) = (cx.weak_entity(), screen.clone());
        let picture = canvas(
            |_, _, _| {},
            move |bounds: Bounds<Pixels>, (), window, cx| {
                let seen = bounds.intersect(&window.content_mask().bounds);
                if seen.size.height > px(0.0) && seen.size.width > px(0.0) {
                    let _ = this.update(cx, |this, _| this.seen_at = window.draw_count());
                }
                let Some(screen) = shown else { return };
                let stats = screen.playback.stats();
                if stats.width == 0 {
                    return;
                }
                let area = picture_in(bounds, &stats);
                let is_full = area == bounds;
                if !is_full {
                    window.paint_quad(fill(bounds, black(1.0)).corner_radii(px(RADIUS)));
                }
                let corners = if is_full { Corners::all(px(RADIUS)) } else { Corners::default() };
                paint_video(window, area, corners, screen);
            },
        );
        let opacity = if cx.reduce_motion() { self.controls.target() } else { self.controls.value() };
        let status = screen.filter(|_| opacity > 0.0).map(|screen| screen.playback.status());
        let controls = status.map(|status| self.render_controls(&status, cx).opacity(opacity));
        let ring = cx.global::<Theme>().text;
        // Before it has ever played, there is only this to press.
        let begin = (self.is_paused && matches!(self.stage, Stage::Waiting)).then(|| {
            div().absolute().inset_0().flex().items_center().justify_center().child(
                div()
                    .size(px(56.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .bg(black(0.6))
                    .child(Icon::Play.view(40.0, white(1.0))),
            )
        });
        div()
            .id("trailer-player")
            .direction(Direction::LeftToRight)
            .absolute()
            .inset_0()
            .cursor_pointer()
            .track_focus(&focus)
            .aria_label(if self.is_paused { "Play the trailer" } else { "Pause the trailer" })
            .on_click(cx.listener(|this, _, _, cx| this.toggle(cx)))
            .on_key_down(cx.listener(Self::on_key))
            .on_mouse_move(cx.listener(|this, _, _, cx| {
                this.moved_at = Some(Instant::now());
                if this.controls.target() < 1.0 {
                    cx.notify();
                }
            }))
            .on_hover(cx.listener(|this, is_over: &bool, _, cx| {
                if !is_over {
                    this.moved_at = None;
                    cx.notify();
                }
            }))
            .child(picture.absolute().inset_0())
            .children(begin)
            .children(controls)
            .child(focus_ring(focus, ring.into(), Margin::NEAR))
    }
}
