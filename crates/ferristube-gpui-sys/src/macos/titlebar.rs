use gpui::{App, Div, Rgba, SharedString, TitlebarOptions, Window, point, px};

// Room for the system's own three buttons, which are at the left end of the bar.
const BUTTONS: f32 = 72.0;
// In the middle of the app's bar, which is higher than usual.
const LEFT: f32 = 20.0;
const TOP: f32 = 21.0;

pub fn titlebar(title: impl Into<SharedString>) -> TitlebarOptions {
    TitlebarOptions {
        title: Some(title.into()),
        appears_transparent: true,
        traffic_light_position: Some(point(px(LEFT), px(TOP))),
    }
}

// Full screen has none. The app can look larger or smaller, but the system's buttons can't.
pub fn buttons_left(window: &Window) -> f32 {
    if window.is_fullscreen() { 0.0 } else { BUTTONS / window.ui_scale() }
}

pub fn buttons_right(_: &Window) -> f32 {
    0.0
}

pub fn window_buttons(_: Rgba, _: &Window, _: &App) -> Option<Div> {
    None
}

pub fn small_window_buttons(_: Rgba, _: &Window, _: &App) -> Option<Div> {
    None
}

pub fn double_click(window: &Window) {
    window.titlebar_double_click();
}
