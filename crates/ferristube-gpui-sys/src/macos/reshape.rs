use gpui::{App, Pixels, Size, Window};
use objc2_foundation::{NSPoint, NSRect, NSSize};

use super::handle::{handle, into_area, work_area};

// To the edges of the screen.
const MARGIN: f64 = 16.0;

// How a window was before `reshape_window`.
#[derive(Clone, Copy)]
pub struct OldShape {
    frame: NSRect,
    smallest: NSSize,
}

// Gives a window another size around the same middle, as far as its screen has room, and another lower limit.
pub fn reshape_window(window: &Window, size: Size<Pixels>, smallest: Size<Pixels>, cx: &App) -> Option<OldShape> {
    // Both are for what is inside, which can be larger or smaller than usual.
    let ui_scale = window.ui_scale();
    let native = |size: Size<Pixels>| NSSize {
        width: f32::from(size.width * ui_scale).into(),
        height: f32::from(size.height * ui_scale).into(),
    };
    let (size, smallest) = (native(size), native(smallest));
    let window = handle(window)?;
    let mut area = work_area(&window)?;
    let old = OldShape { frame: window.frame(), smallest: window.contentMinSize() };
    area.origin.x += MARGIN;
    area.origin.y += MARGIN;
    area.size.width -= 2.0 * MARGIN;
    area.size.height -= 2.0 * MARGIN;
    let mut place = window.frameRectForContentRect(NSRect { origin: old.frame.origin, size });
    place.origin = NSPoint {
        x: old.frame.origin.x + (old.frame.size.width - place.size.width) / 2.0,
        y: old.frame.origin.y + (old.frame.size.height - place.size.height) / 2.0,
    };
    let place = into_area(place, area);
    window.setContentMinSize(smallest);
    // GPUI hears about the new size while it changes, which it can't handle while the window is borrowed.
    cx.foreground_executor().spawn(async move { window.setFrame_display(place, true) }).detach();
    Some(old)
}

impl OldShape {
    // Onto the nearest screen if the one it was on is gone.
    pub fn restore(self, window: &Window, cx: &App) {
        let Some(window) = handle(window) else { return };
        window.setContentMinSize(self.smallest);
        let place = work_area(&window).map_or(self.frame, |screen| into_area(self.frame, screen));
        cx.foreground_executor().spawn(async move { window.setFrame_display(place, true) }).detach();
    }
}
