use gpui::Window;
use objc2::rc::Retained;
use objc2_app_kit::{NSScreen, NSView, NSWindow};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use objc2_quartz_core::CAMetalLayer;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

pub fn handle(window: &Window) -> Option<Retained<NSWindow>> {
    view(window)?.window()
}

// What GPUI draws the window into, which is also how its renderer is known.
pub fn layer(window: &Window) -> Option<Retained<CAMetalLayer>> {
    view(window)?.layer()?.downcast().ok()
}

fn view(window: &Window) -> Option<&NSView> {
    let RawWindowHandle::AppKit(handle) = HasWindowHandle::window_handle(window).ok()?.as_raw() else { return None };
    // SAFETY: the view belongs to GPUI's window, which is alive while it's borrowed, and only the main thread has one.
    Some(unsafe { handle.ns_view.cast::<NSView>().as_ref() })
}

// Of the screen that the window is on, without the menu bar and the Dock. Everything here counts from the lower left.
pub fn work_area(window: &NSWindow) -> Option<NSRect> {
    window.screen().map(|screen: Retained<NSScreen>| screen.visibleFrame())
}

// Moves a rectangle as little as possible to get it into another, and makes it smaller if it has to.
pub fn into_area(place: NSRect, area: NSRect) -> NSRect {
    let size = NSSize { width: place.size.width.min(area.size.width), height: place.size.height.min(area.size.height) };
    let inside = |at: f64, length: f64, start: f64, room: f64| at.min(start + room - length).max(start);
    let origin = NSPoint {
        x: inside(place.origin.x, size.width, area.origin.x, area.size.width),
        y: inside(place.origin.y, size.height, area.origin.y, area.size.height),
    };
    NSRect { origin, size }
}
