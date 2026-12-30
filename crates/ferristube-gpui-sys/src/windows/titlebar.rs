use std::sync::OnceLock;

use gpui::prelude::*;
use gpui::{App, Div, Rgba, SharedString, TitlebarOptions, Window, WindowControlArea, div, px, rgb, white};

const BUTTON_WIDTH: f32 = 46.0;
const CLOSE_HOVER: u32 = 0xc42b1c;
// Windows 11's opacities for a caption button's hover, press and inactive states.
const HOVER: f32 = 0.06;
const PRESS: f32 = 0.04;
const INACTIVE: f32 = 0.36;

const MINIMIZE: &str = "\u{e921}";
const MAXIMIZE: &str = "\u{e922}";
const RESTORE: &str = "\u{e923}";
const CLOSE: &str = "\u{e8bb}";

pub fn buttons_left(_: &Window) -> f32 {
    0.0
}

pub fn buttons_right(_: &Window) -> f32 {
    3.0 * BUTTON_WIDTH
}

pub fn titlebar(title: impl Into<SharedString>) -> TitlebarOptions {
    TitlebarOptions { title: Some(title.into()), appears_transparent: true, traffic_light_position: None }
}

pub fn window_buttons(color: Rgba, window: &Window, cx: &App) -> Option<Div> {
    let maximize = (WindowControlArea::Max, if window.is_maximized() { RESTORE } else { MAXIMIZE });
    let buttons = [(WindowControlArea::Min, MINIMIZE), maximize, (WindowControlArea::Close, CLOSE)];
    (!window.is_fullscreen()).then(|| row(buttons, color, window, cx))
}

// Only minimize and close.
pub fn small_window_buttons(color: Rgba, window: &Window, cx: &App) -> Option<Div> {
    Some(row([(WindowControlArea::Min, MINIMIZE), (WindowControlArea::Close, CLOSE)], color, window, cx))
}

fn row<const N: usize>(buttons: [(WindowControlArea, &'static str); N], color: Rgba, window: &Window, cx: &App) -> Div {
    let is_active = window.is_window_active();
    // GPUI keeps the last pointer position after the pointer leaves the window, which would leave the button in the
    // corner lit.
    let is_hovered = window.is_window_hovered();
    div()
        .flex()
        .h_full()
        .font_family(symbol_font(cx))
        .text_size(px(10.0))
        .text_color(if is_active { color } else { color.opacity(INACTIVE) })
        .children(buttons.map(|(area, glyph)| {
            let is_close = area == WindowControlArea::Close;
            let (background, text) = if is_close { (rgb(CLOSE_HOVER), white().into()) } else { (color, color) };
            let (hover, press) = if is_close { (1.0, 0.9) } else { (HOVER, PRESS) };
            div()
                .id(glyph)
                // A drag area behind the button would win the hit test otherwise.
                .occlude()
                .window_control_area(area)
                .w(px(BUTTON_WIDTH))
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .when(is_hovered, |button| {
                    button
                        .hover(|style| style.bg(background.opacity(hover)).text_color(text))
                        .active(|style| style.bg(background.opacity(press)).text_color(text))
                })
                .child(glyph)
        }))
}

fn symbol_font(cx: &App) -> &'static str {
    static FONT: OnceLock<&str> = OnceLock::new();
    FONT.get_or_init(|| {
        let fluent = "Segoe Fluent Icons";
        let is_installed = cx.text_system().all_font_names().iter().any(|name| name == fluent);
        if is_installed { fluent } else { "Segoe MDL2 Assets" }
    })
}
