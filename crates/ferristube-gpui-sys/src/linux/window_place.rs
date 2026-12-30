use gpui::{App, Pixels, Size, Window, px, size};

use super::on_top::show;

// How large a window is. Where it is belongs to the desktop, so the left and the top are always 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindowPlace {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
    pub is_maximized: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Showing {
    Usual,
    Hidden,
    // Without taking the focus from the program in front.
    Behind,
}

impl WindowPlace {
    pub fn of(window: &Window) -> Option<Self> {
        // The size before it was maximized isn't known, so that one isn't kept.
        let Size { width, height } = window.viewport_size().map(|side| f32::from(side * window.ui_scale()).round());
        let is_maximized = window.is_maximized();
        Some(Self { left: 0, top: 0, right: width as i32, bottom: height as i32, is_maximized })
    }
}

// The window shows already, or is about to. Only a hidden one needs something for it.
pub fn show_window(window: &mut Window, place: Option<WindowPlace>, maximizes: bool, showing: Showing, _: &App) {
    if showing == Showing::Hidden {
        show(window, false);
    }
    let is_maximized = maximizes || place.is_some_and(|place| place.is_maximized);
    if is_maximized {
        if !window.is_maximized() {
            window.zoom_window();
        }
    } else if let Some(WindowPlace { left, top, right, bottom, .. }) = place {
        let scale = window.ui_scale();
        window.resize(size(px((right - left) as f32 / scale), px((bottom - top) as f32 / scale)));
    }
}

// The limit is only told to the desktop when the window opens.
pub fn set_smallest_size(_: &Window, _: Size<Pixels>, _: &App) {}

// The size of the screen that the window is on, in the units of the desktop.
pub fn screen_room(_: &Window) -> Option<(f32, f32)> {
    None
}

pub enum OldShape {}

impl OldShape {
    pub fn restore(self, _: &Window, _: &App) {
        match self {}
    }
}

// Not without another lower limit.
pub fn reshape_window(_: &Window, _: Size<Pixels>, _: Size<Pixels>, _: &App) -> Option<OldShape> {
    None
}
