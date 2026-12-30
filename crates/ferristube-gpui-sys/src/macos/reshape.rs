use gpui::{App, Window};
use objc2_foundation::{NSPoint, NSRect};

use super::handle::{handle, into_area, work_area};
use super::shaped::{first_size, hold, let_go, settle};
use crate::Shape;

// To the edges of the screen.
const MARGIN: f64 = 16.0;

// How a window was before `reshape_window`.
#[derive(Clone, Copy)]
pub struct OldShape {
    frame: NSRect,
}

// Gives a window this height and shape around the same middle, as far as its screen has room. It keeps the shape until
// it's restored.
pub fn reshape_window(window: &Window, shape: Shape, height: f32, cx: &App) -> Option<OldShape> {
    // Both are for what is inside, which can be larger or smaller than usual.
    let ui_scale = window.ui_scale();
    let (shape, height) = (shape.scaled(ui_scale), f64::from(height * ui_scale));
    let window = handle(window)?;
    let mut area = work_area(&window)?;
    let old = OldShape { frame: window.frame() };
    area.origin.x += MARGIN;
    area.origin.y += MARGIN;
    area.size.width -= 2.0 * MARGIN;
    area.size.height -= 2.0 * MARGIN;
    hold(&window, shape)?;
    let size = first_size(&window, height, area)?;
    let mut place = window.frameRectForContentRect(NSRect { origin: old.frame.origin, size });
    place.origin = NSPoint {
        x: old.frame.origin.x + (old.frame.size.width - place.size.width) / 2.0,
        y: old.frame.origin.y + (old.frame.size.height - place.size.height) / 2.0,
    };
    let place = into_area(place, area);
    // GPUI hears about the new size while it changes, which it can't handle while the window is borrowed.
    let place = async move {
        window.setFrame_display(place, true);
        settle(&window);
    };
    cx.foreground_executor().spawn(place).detach();
    Some(old)
}

impl OldShape {
    // Onto the nearest screen if the one it was on is gone.
    pub fn restore(self, window: &Window, cx: &App) {
        let Some(window) = handle(window) else { return };
        let_go(&window);
        let place = work_area(&window).map_or(self.frame, |screen| into_area(self.frame, screen));
        cx.foreground_executor().spawn(async move { window.setFrame_display(place, true) }).detach();
    }
}
