use std::mem::replace;
use std::time::{Duration, Instant};

use ferristube_gpui_sys::{set_floating_ratio, watch_display};
use gpui::prelude::*;
use gpui::{
    Context, Direction, DispatchPhase, Div, KeyDownEvent, MouseMoveEvent, Subscription, Task, WeakEntity, Window,
    canvas, div, px,
};

use super::view::{PlayerEvent, PlayerView, Shape, Stage};
use crate::icons::Icon;
use crate::saved_windows::{PlaceKeeper, keep_pip};
use crate::shortcuts::Shortcut;
use crate::theme::{Theme, black, white};

const CONTROLS_TIME: Duration = Duration::from_secs(3);
// The mouse also leaves the window for a moment on its way from a button to the part that moves the window.
const LEAVE_TIME: Duration = Duration::from_millis(150);
const ASPECT: f32 = 16.0 / 9.0;
// Qualities of one video differ by less, because their sizes are whole pixels.
const RATIO_SLACK: f32 = 0.01;

pub struct PipState {
    ratio: f32,
    is_hovered: bool,
    controls_until: Instant,
    timer: Option<Task<()>>,
}

impl PipState {
    pub fn new(ratio: f32) -> Self {
        Self { ratio, is_hovered: false, controls_until: Instant::now(), timer: None }
    }
}

// The window's content: the player itself, which shows a message everywhere else meanwhile.
pub struct PipView {
    // The main window owns it, and closing that one has to end the playback.
    player: WeakEntity<PlayerView>,
    _activation: Subscription,
    _place: PlaceKeeper,
}

impl PipView {
    pub fn new(player: WeakEntity<PlayerView>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        watch_display(window, cx);
        if let Some(player) = player.upgrade() {
            window.focus(&player.read(cx).focus.clone(), cx);
        }
        let closed = player.clone();
        window.on_window_should_close(cx, move |_, cx| {
            // The app takes the video back first, and then removes the window.
            closed.update(cx, |_, cx| cx.emit(PlayerEvent::Close)).is_err()
        });
        let activation = cx.observe_window_activation(window, |this, _, cx| {
            let _ = this.player.update(cx, |player, cx| player.end_hold(cx));
        });
        Self { player, _activation: activation, _place: PlaceKeeper::start(window, cx, keep_pip) }
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let is_used = self.player.update(cx, |player, cx| match Shortcut::of(&event.keystroke) {
            Some(Shortcut::Close) => {
                cx.emit(PlayerEvent::Close);
                true
            }
            Some(
                Shortcut::PlayPause
                | Shortcut::PlayFast
                | Shortcut::Back5
                | Shortcut::Forward5
                | Shortcut::Back10
                | Shortcut::Forward10
                | Shortcut::Mute
                | Shortcut::Louder
                | Shortcut::Quieter
                | Shortcut::Captions,
            ) => player.on_key(event, window, cx),
            _ => false,
        });
        if is_used.unwrap_or(false) {
            cx.stop_propagation();
        }
    }
}

impl Render for PipView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .direction(Direction::LeftToRight)
            .bg(black(1.0))
            .font_family(cx.global::<Theme>().font.clone())
            .on_key_down(cx.listener(Self::on_key))
            .children(self.player.upgrade())
    }
}

impl PlayerView {
    pub fn is_open(&self) -> bool {
        !matches!(self.stage, Stage::Idle)
    }

    pub fn pause(&mut self, cx: &mut Context<Self>) {
        self.set_playing(false, cx);
    }

    pub fn resume(&mut self, cx: &mut Context<Self>) {
        self.set_playing(true, cx);
    }

    // Its width divided by its height.
    pub fn picture_ratio(&self) -> f32 {
        let stats = self.screen().map(|screen| screen.playback.stats());
        let known = stats.filter(|stats| stats.width > 0 && stats.height > 0 && !stats.is_sphere);
        known.map_or(ASPECT, |stats| stats.width as f32 / stats.height as f32)
    }

    // An ad and its video can have different shapes.
    pub(super) fn fit_pip(&mut self, window: &Window) {
        if !self.is_pip() {
            return;
        }
        let ratio = self.picture_ratio();
        if (ratio / self.pip.ratio - 1.0).abs() > RATIO_SLACK {
            self.pip.ratio = ratio;
            set_floating_ratio(window, ratio);
        }
    }

    pub(super) fn are_pip_controls_visible(&self) -> bool {
        Instant::now() < self.pip.controls_until || (self.pip.is_hovered && !self.is_playing())
    }

    pub(super) fn show_pip_controls(&mut self, cx: &mut Context<Self>) {
        self.keep_pip_controls(CONTROLS_TIME, cx);
    }

    fn keep_pip_controls(&mut self, time: Duration, cx: &mut Context<Self>) {
        let were_visible = self.are_controls_visible();
        self.pip.controls_until = Instant::now() + time;
        if self.pip.timer.is_none() || time < CONTROLS_TIME {
            self.pip.timer = Some(cx.spawn(async move |this, cx| {
                while let Ok(until) = this.read_with(cx, |this, _| this.pip.controls_until) {
                    let left = until.saturating_duration_since(Instant::now());
                    if left.is_zero() {
                        break;
                    }
                    cx.background_executor().timer(left).await;
                }
                let _ = this.update(cx, |this, cx| {
                    this.pip.timer = None;
                    cx.notify();
                });
            }));
        }
        if !were_visible {
            cx.notify();
        }
    }

    // GPUI redraws a window that the mouse enters or leaves, but elements only hear about moves inside it.
    pub(super) fn leave_pip_controls(&mut self, window: &Window, cx: &mut Context<Self>) {
        if !self.is_pip() {
            return;
        }
        let is_hovered = window.is_window_hovered();
        if replace(&mut self.pip.is_hovered, is_hovered) && !is_hovered {
            self.keep_pip_controls(LEAVE_TIME, cx);
        }
    }

    // The buttons hide the mouse from the part around them, so that pressing one doesn't move the window.
    pub(super) fn watch_pip_mouse(cx: &Context<Self>) -> impl IntoElement + use<> {
        let this = cx.weak_entity();
        canvas(
            |_, _, _| (),
            move |_, (), window, _| {
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                    if phase == DispatchPhase::Capture {
                        let _ = this.update(cx, |this, cx| this.on_mouse_move(event, window, cx));
                    }
                });
            },
        )
        .absolute()
        .size_0()
    }

    // Whether the video shows in another window than this one.
    pub(super) fn is_elsewhere(&self, window: &Window) -> bool {
        matches!(self.shape, Shape::Pip(shown_in) if shown_in != window.window_handle().window_id())
    }

    pub(super) fn render_elsewhere(&self, window: &Window, cx: &Context<Self>) -> Div {
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_4()
            .rounded(Self::page_radius(window, cx))
            .bg(black(1.0))
            .text_color(white(1.0))
            .text_size(px(16.0))
            .child(Icon::PictureInPicture.view(48.0, white(0.7)))
            .child("Playing in picture-in-picture")
            .child(
                div()
                    .id("leave-pip")
                    .h(px(36.0))
                    .px_4()
                    .flex()
                    .items_center()
                    .rounded_full()
                    .bg(white(0.1))
                    .hover(|style| style.bg(white(0.2)))
                    .cursor_pointer()
                    .text_size(px(14.0))
                    .child("Back")
                    .on_click(cx.listener(|_, _, _, cx| {
                        cx.stop_propagation();
                        cx.emit(PlayerEvent::Expand);
                    })),
            )
    }
}
