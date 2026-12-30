use std::time::{Duration, Instant};

use ferristube_gpui_sys::{MovesWindow, OldShape, buttons_left, reshape_window, small_window_buttons};
use gpui::prelude::*;
use gpui::{
    AnyWindowHandle, ClickEvent, Context, Direction, DispatchPhase, Div, MouseMoveEvent, Pixels, Point, Size, Stateful,
    Subscription, Task, Window, canvas, div, px, size,
};

use super::ShortsPage;
use super::layout::{ARROW, ARROW_MARGIN, ASPECT};
use crate::icons::Icon;
use crate::motion::{APPEAR, HIDE_CONTROLS, SHOW_CONTROLS, Transition, VANISH};
use crate::settings::Settings;
use crate::theme::Theme;
use crate::tooltip::tooltip;

pub const MODE: &str = "Shorts mode";
pub const EXIT_MODE: &str = "Exit Shorts mode";
// Above the player, to drag the window by.
pub const STRIP: f32 = 32.0;
const TALLEST: f32 = 900.0;
// Between the window and the edges of the screen.
const AROUND: f32 = 24.0;
const SMALLEST: Size<Pixels> = Size { width: px(320.0), height: px(480.0) };
const STILL: Duration = Duration::from_secs(3);
// After the last change of the window's size.
const SETTLE: Duration = Duration::from_millis(500);

// While the whole window is a tall player.
pub struct Mode {
    window: AnyWindowHandle,
    old: OldShape,
    // The size that the window has got. Any other one was chosen by hand.
    given: Option<Size<Pixels>>,
    settle: Option<Task<()>>,
    mouse: (Point<Pixels>, Instant),
    // Ends when the mouse has been still for long enough.
    awake: Option<Task<()>>,
    controls: Transition,
    _bounds: Subscription,
}

impl ShortsPage {
    pub fn is_in_mode(&self) -> bool {
        self.mode.is_some()
    }

    pub(super) fn is_mouse_still(&self) -> bool {
        self.mode.as_ref().is_some_and(|mode| mode.awake.is_none())
    }

    pub(super) fn toggle_mode(&mut self, window: AnyWindowHandle, cx: &mut Context<Self>) {
        if self.mode.is_some() {
            self.leave_mode(cx);
            return;
        }
        let this = cx.weak_entity();
        cx.defer(move |cx| {
            let _ = window.update(cx, |_, window, cx| this.update(cx, |this, cx| this.enter_mode(window, cx)));
        });
    }

    fn enter_mode(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.mode.is_some() || !self.is_open || window.is_fullscreen() {
            return;
        }
        let chosen = cx.global::<Settings>().shorts_window;
        let wanted = chosen.map(|[width, height]| size(px(width), px(height))).unwrap_or_else(|| {
            let screen = window
                .display(cx)
                .map_or(TALLEST, |screen| f32::from(screen.visible_bounds().size.height) / window.ui_scale());
            let height = (screen - 2.0 * AROUND).min(TALLEST);
            size(px(((height - STRIP) * ASPECT).round()), px(height))
        });
        let Some(old) = reshape_window(window, wanted, SMALLEST, cx) else { return };
        self.mode = Some(Mode {
            window: window.window_handle(),
            old,
            given: None,
            settle: None,
            mouse: (window.mouse_position(), Instant::now()),
            awake: None,
            controls: Transition::at(1.0),
            _bounds: cx.observe_window_bounds(window, Self::on_resized),
        });
        self.on_resized(window, cx);
        self.wake_controls(cx);
        cx.notify();
    }

    pub(super) fn leave_mode(&mut self, cx: &mut Context<Self>) {
        let Some(mode) = self.mode.take() else { return };
        cx.defer(move |cx| {
            let _ = mode.window.update(cx, |_, window, cx| {
                if window.is_fullscreen() {
                    window.toggle_fullscreen();
                }
                mode.old.restore(window, cx);
            });
        });
        cx.notify();
    }

    fn on_resized(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mode) = &mut self.mode else { return };
        if window.is_fullscreen() || window.is_maximized() {
            mode.settle = None;
            return;
        }
        let size = window.viewport_size();
        mode.settle = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SETTLE).await;
            let _ = this.update(cx, |this, cx| this.keep_size(size, cx));
        }));
    }

    fn keep_size(&mut self, size: Size<Pixels>, cx: &mut Context<Self>) {
        let Some(mode) = &mut self.mode else { return };
        let is_close = |a: Pixels, b: Pixels| (a - b).abs() <= px(1.0);
        let is_chosen =
            mode.given.is_some_and(|given| !is_close(given.width, size.width) || !is_close(given.height, size.height));
        mode.given = Some(size);
        if is_chosen {
            let settings = cx.global_mut::<Settings>();
            settings.shorts_window = Some([size.width.into(), size.height.into()]);
            cx.global::<Settings>().save(cx);
        }
    }

    fn on_mouse_moved(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(mode) = &mut self.mode else { return };
        // Windows also reports a mouse that lies still.
        if mode.mouse.0 != position {
            mode.mouse = (position, Instant::now());
            self.wake_controls(cx);
        }
    }

    fn wake_controls(&mut self, cx: &mut Context<Self>) {
        let Some(mode) = self.mode.as_mut().filter(|mode| mode.awake.is_none()) else { return };
        mode.mouse.1 = Instant::now();
        mode.awake = Some(cx.spawn(async move |this, cx| {
            let mut left = STILL;
            while !left.is_zero() {
                cx.background_executor().timer(left).await;
                let rest = this.update(cx, |this, _| {
                    this.mode.as_ref().map_or(Duration::ZERO, |mode| STILL.saturating_sub(mode.mouse.1.elapsed()))
                });
                left = rest.unwrap_or_default();
            }
            let _ = this.update(cx, |this, cx| {
                if let Some(mode) = &mut this.mode {
                    mode.awake = None;
                    cx.notify();
                }
            });
        }));
        cx.notify();
    }

    pub(super) fn render_mode_button(cx: &Context<Self>) -> Stateful<Div> {
        let theme = cx.global::<Theme>();
        let (hover, pressed) = (theme.chip_hover, theme.text.opacity(0.3));
        div()
            .id("shorts-mode")
            .absolute()
            .top_4()
            .right(px(ARROW_MARGIN))
            .size(px(ARROW))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .bg(theme.chip)
            .cursor_pointer()
            .hover(move |style| style.bg(hover))
            .active(move |style| style.bg(pressed))
            .tooltip(tooltip(MODE))
            .child(Icon::ShortsMode.view(24.0, theme.text))
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                window.focus(&this.player.read(cx).focus.clone(), cx);
                this.toggle_mode(window.window_handle(), cx);
            }))
    }

    pub(super) fn render_strip(&mut self, window: &Window, cx: &Context<Self>) -> Option<Div> {
        let is_still = self.is_mouse_still();
        let mode = self.mode.as_mut().filter(|_| !window.is_fullscreen())?;
        let (to, time, curve) = if is_still { (0.0, HIDE_CONTROLS, VANISH) } else { (1.0, SHOW_CONTROLS, APPEAR) };
        mode.controls.go(to, time, curve);
        let opacity = if cx.reduce_motion() { to } else { mode.controls.value() };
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
