use ferristube_look::buttons::{focusable, pill, strong, tick_mark};
use gpui::prelude::*;
use gpui::{
    App, Direction, Div, ElementId, FontWeight, Role, SharedString, Stateful, Toggled, Window, WindowControlArea, div,
    px, rgb, white,
};

use crate::colors::Colors;
use crate::deed::Deed;
use crate::words::{Words, spoken};

const BUTTON: f32 = 36.0;
// Without the ring around a button that has the focus.
const BUTTON_PADDING: f32 = 14.0;
const TICK: f32 = 18.0;
const CLOSE: &str = "\u{e8bb}";
const CLOSE_WIDTH: f32 = 46.0;
const CLOSE_HEIGHT: f32 = 32.0;
const CLOSE_HOVER: u32 = 0xc42b1c;

pub fn button_height(scale: f32) -> f32 {
    BUTTON * scale
}

pub fn button(deed: Deed, is_main: bool, scale: f32, words: &Words, colors: &Colors) -> Stateful<Div> {
    let (theme, label) = (&colors.theme, deed.label(words));
    let button = if is_main { strong(deed.id(), theme) } else { pill(deed.id(), theme) };
    let button = button
        .role(Role::Button)
        .aria_label(label)
        .h(px(button_height(scale)))
        .px(px(BUTTON_PADDING * scale))
        .child(label);
    let Some(contrast) = colors.contrast else { return button };
    let (chosen, text) = (rgb(contrast.chosen), rgb(contrast.chosen_text));
    let button = button.border_color(rgb(contrast.button_text)).hover(move |style| style.bg(chosen).text_color(text));
    if is_main {
        let ring = theme.text;
        button.bg(chosen).focus_visible(move |style| style.border_color(ring))
    } else {
        button.text_color(rgb(contrast.button_text)).focus_visible(move |style| style.border_color(chosen))
    }
}

pub fn checkbox(id: &'static str, label: SharedString, is_on: bool, scale: f32, colors: &Colors) -> Stateful<Div> {
    focusable(id, &colors.theme)
        .role(Role::CheckBox)
        .aria_label(label.clone())
        .aria_toggled(if is_on { Toggled::True } else { Toggled::False })
        // The ring is beside the row, so that it stands in line with everything else.
        .mx(px(-6.0))
        .px(px(4.0))
        .py(px(4.0))
        .flex()
        .items_start()
        .gap(px(10.0))
        .rounded(px(4.0))
        .child(tick_mark(TICK * scale, is_on, &colors.theme).mt(px(scale)))
        .child(div().flex_1().min_w_0().child(label))
}

// Text that a screen reader finds too. It takes what a label says from its value.
pub fn spoken_text(id: impl Into<ElementId>, text: SharedString) -> Stateful<Div> {
    div().id(id).role(Role::Label).aria_value(spoken(&text)).child(text)
}

pub fn link(id: &'static str, label: &'static str, colors: &Colors) -> Stateful<Div> {
    focusable(id, &colors.theme)
        .role(Role::Link)
        .aria_label(label)
        .mx(px(-2.0))
        .rounded(px(4.0))
        .text_color(colors.theme.link)
        .hover(|style| style.underline())
        .child(label)
}

pub fn folder_row(folder: SharedString, change: Stateful<Div>, colors: &Colors) -> Div {
    let theme = &colors.theme;
    div()
        .flex_none()
        .flex()
        .items_center()
        .gap_3()
        .px_3()
        .py(px(6.0))
        .rounded(px(8.0))
        .map(|row| match colors.contrast {
            Some(_) => row.border_1().border_color(theme.text),
            None => row.bg(theme.chip),
        })
        .child(
            div()
                .id("folder")
                .role(Role::Label)
                .aria_value(spoken(&folder))
                .flex_1()
                .min_w_0()
                .direction(Direction::LeftToRight)
                .child(folder),
        )
        .child(change.px(px(2.0)).py(px(2.0)).font_weight(FontWeight::MEDIUM))
}

// As on every window of Windows.
pub fn close_cross(font: &'static str, label: &'static str, window: &Window, colors: &Colors) -> Stateful<Div> {
    let is_hovered = window.is_window_hovered();
    div()
        .id("close-window")
        .role(Role::Button)
        .aria_label(label)
        .absolute()
        .top_0()
        .right_0()
        .w(px(CLOSE_WIDTH))
        .h(px(CLOSE_HEIGHT))
        .flex()
        .items_center()
        .justify_center()
        // The bar that moves the window is behind it.
        .occlude()
        .window_control_area(WindowControlArea::Close)
        .font_family(font)
        .text_color(colors.theme.text)
        .when(is_hovered, |cross| cross.hover(|style| style.bg(rgb(CLOSE_HOVER)).text_color(white())))
        // It keeps its size with large text, as Windows' own does.
        .child(div().text_size(px(10.0 / f32::from(window.text_sizes().scaled(px(10.0))) * 10.0)).child(CLOSE))
}

pub fn symbol_font(cx: &App) -> &'static str {
    let fluent = "Segoe Fluent Icons";
    let is_there = cx.text_system().all_font_names().iter().any(|name| name == fluent);
    if is_there { fluent } else { "Segoe MDL2 Assets" }
}
