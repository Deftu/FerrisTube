use gpui::prelude::*;
use gpui::{App, Div, Entity, FocusHandle, Focusable, MouseButton, Window, div, px};

use crate::text_input::TextInput;
use crate::theme::Theme;

const HEIGHT: f32 = 40.0;

// A text input in a frame, which Tab goes to.
pub struct Field {
    pub input: Entity<TextInput>,
    // The input can't be a tab stop itself, so an empty element before it stands in for it.
    stop: FocusHandle,
}

impl Field {
    pub fn new(input: Entity<TextInput>, cx: &App) -> Self {
        Self { input, stop: cx.focus_handle().tab_index(0) }
    }

    pub fn is_focused(&self, window: &Window, cx: &App) -> bool {
        self.input.focus_handle(cx).is_focused(window)
    }

    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.input.focus_handle(cx), cx);
    }

    // Call it before the focus moves on.
    pub fn before_tab(&self, window: &mut Window, cx: &mut App) {
        if self.is_focused(window, cx) {
            window.focus(&self.stop, cx);
        }
    }

    pub fn after_tab(&self, window: &mut Window, cx: &mut App) {
        if self.stop.is_focused(window) {
            self.focus(window, cx);
        }
    }

    pub fn clear(&self, cx: &mut App) {
        self.input.update(cx, |input, cx| input.set_text("", cx));
    }

    pub fn has_text(&self, cx: &App) -> bool {
        !self.input.read(cx).text().trim().is_empty()
    }

    pub fn view(&self, is_active: bool, theme: &Theme, window: &Window, cx: &App) -> Div {
        let is_focused = self.is_focused(window, cx);
        let focus = self.input.focus_handle(cx);
        div()
            .h(px(HEIGHT))
            .min_w_0()
            .flex()
            .items_center()
            .rounded_full()
            .border_1()
            .border_color(if is_focused { theme.link } else { theme.outline })
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                window.focus(&focus, cx);
                window.prevent_default();
            })
            .child(div().track_focus(&self.stop.clone().tab_stop(is_active)))
    }
}
