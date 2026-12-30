use std::time::Duration;

use ferristube_gpui_sys::{OldShape, Shape, Standing, change_shape, reshape_window, standing};
use gpui::prelude::*;
use gpui::{AnyWindowHandle, ClickEvent, Context, Div, Pixels, Size, Stateful, Subscription, Task, Window, div, px};

use super::ShortsPage;
use super::beside::Beside;
use super::layout::{ARROW, ARROW_MARGIN, ASPECT, tall_width};
use super::strip::{STRIP, Strip};
use crate::icons::Icon;
use crate::player::Zoom;
use crate::settings::Settings;
use crate::theme::Theme;
use crate::tooltip::tooltip;

pub const MODE: &str = "Shorts mode";
pub const EXIT_MODE: &str = "Exit Shorts mode";
const TALLEST: f32 = 900.0;
// Between the window and the edges of the screen.
const AROUND: f32 = 24.0;
const SHAPE: Shape = Shape { ratio: ASPECT, strip: STRIP, smallest_width: 280.0 };
// After the last change of the window's size.
const SETTLE: Duration = Duration::from_millis(500);

// While the whole window is a tall player.
pub struct Mode {
    window: AnyWindowHandle,
    old: OldShape,
    // The height that the window has got. Any other one was chosen by hand.
    given: Option<Pixels>,
    settle: Option<Task<()>>,
    ui_scale: f32,
    pub(super) strip: Strip,
    pub(super) beside: Beside,
    _bounds: Subscription,
}

impl ShortsPage {
    pub fn is_in_mode(&self) -> bool {
        self.mode.is_some()
    }

    pub(super) fn is_mouse_still(&self) -> bool {
        self.mode.as_ref().is_some_and(|mode| mode.strip.is_mouse_still())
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
        // The width follows from the height, also for a size that was saved with another shape.
        let height = cx.global::<Settings>().shorts_window.map_or_else(
            || {
                let screen = window
                    .display(cx)
                    .map_or(TALLEST, |screen| f32::from(screen.visible_bounds().size.height) / window.ui_scale());
                (screen - 2.0 * AROUND).min(TALLEST)
            },
            |[_, height]| height,
        );
        let Some(old) = reshape_window(window, SHAPE, height, cx) else { return };
        self.mode = Some(Mode {
            window: window.window_handle(),
            old,
            given: None,
            settle: None,
            ui_scale: window.ui_scale(),
            strip: Strip::new(window),
            beside: Beside::default(),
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
        if mode.ui_scale != window.ui_scale() {
            mode.ui_scale = window.ui_scale();
            change_shape(window, SHAPE, cx);
        }
        let window = mode.window;
        mode.settle = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SETTLE).await;
            let _ = window.update(cx, |_, window, cx| this.update(cx, |this, cx| this.on_settled(window, cx)));
        }));
    }

    fn on_settled(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match standing(window) {
            _ if window.is_fullscreen() || Zoom::look(cx).is_some() => {}
            Standing::Fixed => {}
            // Letting go of it doesn't change its size once more.
            Standing::Held => self.on_resized(window, cx),
            Standing::Free => self.keep_size(window.viewport_size(), cx),
        }
    }

    // Without what is beside the player.
    fn keep_size(&mut self, size: Size<Pixels>, cx: &mut Context<Self>) {
        let Some(mode) = &mut self.mode else { return };
        let is_chosen = mode.given.is_some_and(|given| (given - size.height).abs() > px(1.0));
        mode.given = Some(size.height);
        if is_chosen {
            let height = f32::from(size.height);
            let settings = cx.global_mut::<Settings>();
            settings.shorts_window = Some([tall_width(f32::from(size.width), height - STRIP).round(), height]);
            cx.global::<Settings>().save(cx);
        }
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
}
