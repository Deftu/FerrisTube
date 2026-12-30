use gpui::{App, Pixels, Size, Window};
use objc2_foundation::{NSPoint, NSRect, NSSize};

use super::handle::{handle, into_area, work_area};
use super::shaped::put_off_smallest_size;

// Where a window is on the desktop. As everywhere on a Mac, the top has a larger number than the bottom, so here they
// are the other way round: `top` is the lower edge.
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
        let window = handle(window)?;
        let NSRect { origin, size } = window.frame();
        Some(Self {
            left: origin.x as i32,
            top: origin.y as i32,
            right: (origin.x + size.width) as i32,
            bottom: (origin.y + size.height) as i32,
            is_maximized: window.isZoomed(),
        })
    }

    fn frame(self) -> NSRect {
        let (left, low) = (f64::from(self.left), f64::from(self.top));
        let size = NSSize { width: f64::from(self.right) - left, height: f64::from(self.bottom) - low };
        NSRect { origin: NSPoint { x: left, y: low }, size }
    }
}

// For a window that opened hidden.
pub fn show_window(window: &mut Window, place: Option<WindowPlace>, maximizes: bool, showing: Showing, cx: &App) {
    let Some(window) = handle(window) else { return };
    // GPUI hears about the new size while it changes, which it can't handle while the window is borrowed.
    let show = async move {
        if let Some(place) = place {
            window.setFrame_display(place.frame(), true);
            // The screen it was on may be gone.
            if let Some(screen) = work_area(&window) {
                window.setFrame_display(into_area(place.frame(), screen), true);
            }
        }
        if (maximizes || place.is_some_and(|place| place.is_maximized)) && !window.isZoomed() {
            window.zoom(None);
        }
        match showing {
            Showing::Hidden => window.orderOut(None),
            Showing::Behind => window.orderFrontRegardless(),
            Showing::Usual => window.makeKeyAndOrderFront(None),
        }
    };
    cx.foreground_executor().spawn(show).detach();
}

// What people can't make the window smaller than. A window that is smaller now grows, as far as its screen has room.
pub fn set_smallest_size(window: &Window, smallest: Size<Pixels>, cx: &App) {
    let Some(window) = handle(window) else { return };
    let smallest = NSSize { width: f32::from(smallest.width).into(), height: f32::from(smallest.height).into() };
    if put_off_smallest_size(&window, smallest) {
        return;
    }
    window.setContentMinSize(smallest);
    let grow = async move {
        let now = window.contentRectForFrameRect(window.frame());
        let size = NSSize { width: now.size.width.max(smallest.width), height: now.size.height.max(smallest.height) };
        let Some(screen) = work_area(&window) else { return };
        if size != now.size && !window.isZoomed() {
            let place = window.frameRectForContentRect(NSRect { origin: now.origin, size });
            window.setFrame_display(into_area(place, screen), true);
        }
    };
    cx.foreground_executor().spawn(grow).detach();
}

// The size of the screen that the window is on, without the menu bar and the Dock.
pub fn screen_room(window: &Window) -> Option<(f32, f32)> {
    let NSSize { width, height } = work_area(&*handle(window)?)?.size;
    Some((width as f32, height as f32))
}
