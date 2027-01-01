use gpui::prelude::*;
use gpui::{
    AnyElement, App, Div, FocusHandle, FontWeight, KeyDownEvent, Role, ScrollHandle, SharedString, Stateful, Window,
    anchored, deferred, div, point, px,
};

use crate::form::focusable;
use crate::motion::Look;
use crate::popover::{Origin, card, popover};
use crate::theme::{Theme, black};

const MARGIN: f32 = 16.0;

pub struct Dialog {
    pub look: Look,
    pub width: f32,
    pub title: SharedString,
    pub body: AnyElement,
    pub buttons: Vec<Stateful<Div>>,
}

impl Dialog {
    // In the middle of the window, over everything else. A click beside it is what `on_dismiss` is for.
    pub fn view(
        self,
        theme: &Theme,
        window: &Window,
        on_dismiss: impl Fn(&mut Window, &mut App) + 'static,
    ) -> AnyElement {
        self.view_scrolled(None, theme, window, on_dismiss)
    }

    // `scroll` is for a body that can be taller than the window and has more than one stop for Tab.
    pub fn view_scrolled(
        self,
        scroll: Option<&ScrollHandle>,
        theme: &Theme,
        window: &Window,
        on_dismiss: impl Fn(&mut Window, &mut App) + 'static,
    ) -> AnyElement {
        let view = window.viewport_size();
        let content = div()
            .id("dialog")
            .role(Role::Dialog)
            .aria_label(self.title.clone())
            .occlude()
            .text_area("dialog")
            .selectable(true)
            .w(px(self.width).min(view.width - px(2.0 * MARGIN)))
            .max_h(view.height - px(2.0 * MARGIN))
            .flex()
            .flex_col()
            .py_6()
            .text_color(theme.text)
            .text_size(px(14.0))
            .line_height(px(20.0))
            .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .id("dialog-title")
                    .role(Role::Heading)
                    .aria_label(self.title.clone())
                    .flex_none()
                    .px_6()
                    .text_size(px(20.0))
                    .line_height(px(28.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(self.title),
            )
            .child(
                div()
                    .id("dialog-body")
                    .min_h_0()
                    .px_6()
                    .overflow_y_scroll()
                    .when_some(scroll, |body, scroll| body.track_scroll(scroll))
                    .child(self.body),
            )
            .child(div().flex_none().px_6().pt_6().flex().justify_end().gap_2().children(self.buttons));
        let shade = div()
            .w(view.width)
            .h(view.height)
            .flex()
            .items_center()
            .justify_center()
            .bg(black(0.5 * self.look.value))
            .when(!self.look.is_leaving, |shade| {
                shade.occlude().on_any_mouse_down(move |_, window, cx| {
                    cx.stop_propagation();
                    window.prevent_default();
                    on_dismiss(window, cx);
                })
            })
            .child(popover(self.look, Origin::CENTER, card(theme), content));
        let shade = anchored().position(point(px(0.0), px(0.0))).child(shade);
        deferred(shade).with_priority(3).into_any_element()
    }
}

pub fn dialog_button(id: &'static str, label: impl Into<SharedString>, theme: &Theme) -> Stateful<Div> {
    let (hover, pressed) = (theme.chip, theme.chip_hover);
    let label = label.into();
    focusable(id, theme)
        .role(Role::Button)
        .aria_label(label.clone())
        .h(px(36.0))
        .px_4()
        .flex()
        .items_center()
        .rounded_full()
        .font_weight(FontWeight::MEDIUM)
        .hover(move |style| style.bg(hover))
        .active(move |style| style.bg(pressed))
        .child(label)
}

// There is nowhere else to go with Tab while a dialog is open.
pub fn cycle_focus(stops: &[&FocusHandle], is_back: bool, window: &mut Window, cx: &mut App) {
    let step = if is_back { stops.len().saturating_sub(1) } else { 1 };
    let next = stops.iter().position(|stop| stop.is_focused(window)).map_or(0, |now| (now + step) % stops.len());
    if let Some(next) = stops.get(next) {
        window.focus(next, cx);
    }
}

// Whether the key belongs to the dialog's frame: Escape and Tab.
pub fn frame_key(event: &KeyDownEvent, stops: &[&FocusHandle], window: &mut Window, cx: &mut App) -> Option<FrameKey> {
    match event.keystroke.key.as_str() {
        "escape" => Some(FrameKey::Close),
        "tab" => {
            cycle_focus(stops, event.keystroke.modifiers.shift, window, cx);
            Some(FrameKey::Moved)
        }
        _ => None,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FrameKey {
    Close,
    Moved,
}
