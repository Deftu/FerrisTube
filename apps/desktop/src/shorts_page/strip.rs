use std::time::{Duration, Instant};

use ferristube_gpui_sys::{MovesWindow, buttons_left, small_window_buttons};
use gpui::prelude::*;
use gpui::{Context, Direction, DispatchPhase, Div, MouseMoveEvent, Pixels, Point, Task, Window, canvas, div, px};

use super::ShortsPage;
use super::mode::EXIT_MODE;
use crate::icons::Icon;
use crate::motion::{APPEAR, HIDE_CONTROLS, SHOW_CONTROLS, Transition, VANISH};
use crate::theme::Theme;
use crate::tooltip::tooltip;

// Above the player, to drag the window by.
pub const STRIP: f32 = 32.0;
const STILL: Duration = Duration::from_secs(3);

// The strip's buttons. They go, as the player's do, while the mouse lies still.
pub struct Strip {
    mouse: (Point<Pixels>, Instant),
    // Ends when the mouse has been still for long enough.
    awake: Option<Task<()>>,
    controls: Transition,
}

impl Strip {
    pub fn new(window: &Window) -> Self {
        Self { mouse: (window.mouse_position(), Instant::now()), awake: None, controls: Transition::at(1.0) }
    }

    pub fn is_mouse_still(&self) -> bool {
        self.awake.is_none()
    }
}

impl ShortsPage {
    fn on_mouse_moved(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(mode) = &mut self.mode else { return };
        // Windows also reports a mouse that lies still.
        if mode.strip.mouse.0 != position {
            mode.strip.mouse = (position, Instant::now());
            self.wake_controls(cx);
        }
    }

    pub(super) fn wake_controls(&mut self, cx: &mut Context<Self>) {
        let Some(mode) = self.mode.as_mut().filter(|mode| mode.strip.awake.is_none()) else { return };
        mode.strip.mouse.1 = Instant::now();
        mode.strip.awake = Some(cx.spawn(async move |this, cx| {
            let mut left = STILL;
            while !left.is_zero() {
                cx.background_executor().timer(left).await;
                let rest = this.update(cx, |this, _| {
                    this.mode.as_ref().map_or(Duration::ZERO, |mode| STILL.saturating_sub(mode.strip.mouse.1.elapsed()))
                });
                left = rest.unwrap_or_default();
            }
            let _ = this.update(cx, |this, cx| {
                if let Some(mode) = &mut this.mode {
                    mode.strip.awake = None;
                    cx.notify();
                }
            });
        }));
        cx.notify();
    }

    pub(super) fn render_strip(&mut self, window: &Window, cx: &Context<Self>) -> Option<Div> {
        let is_still = self.is_mouse_still();
        let strip = &mut self.mode.as_mut().filter(|_| !window.is_fullscreen())?.strip;
        let (to, time, curve) = if is_still { (0.0, HIDE_CONTROLS, VANISH) } else { (1.0, SHOW_CONTROLS, APPEAR) };
        strip.controls.go(to, time, curve);
        let opacity = if cx.reduce_motion() { to } else { strip.controls.value() };
        if opacity != to {
            window.request_animation_frame();
        }
        let theme = cx.global::<Theme>();
        let hover = theme.chip;
        let exit = div()
            .id("exit-shorts-mode")
            // The window can be dragged by everything that doesn't occlude the strip.
            .occlude()
            .w(px(46.0))
            .h_full()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(move |style| style.bg(hover))
            .tooltip(tooltip(EXIT_MODE))
            .child(Icon::ShortsMode.view(18.0, theme.text))
            .on_click(cx.listener(|this, _, _, cx| this.leave_mode(cx)));
        let this = cx.weak_entity();
        // Hears the mouse everywhere in the window, also over what occludes the page.
        let mouse = canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture {
                        let _ = this.update(cx, |this, cx| this.on_mouse_moved(event.position, cx));
                    }
                });
            },
        );
        Some(
            div()
                .flex_none()
                // The system's buttons never change sides.
                .direction(Direction::LeftToRight)
                .h(px(STRIP))
                .w_full()
                .bg(theme.background)
                .moves_window()
                .child(mouse.absolute().size_0())
                .child(
                    div()
                        .size_full()
                        .pl(px(buttons_left(window)))
                        .flex()
                        .justify_between()
                        .opacity(opacity)
                        .child(exit)
                        .children(small_window_buttons(theme.text, window, cx)),
                ),
        )
    }
}
