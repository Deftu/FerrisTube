use dispatch2::{DispatchQueue, MainThreadBound};
use gpui::Window;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSFloatingWindowLevel, NSWindow, NSWindowCollectionBehavior};
use objc2_foundation::{NSPoint, NSRect, NSSize};

use super::handle::{handle, into_area, work_area};

const MIN_WIDTH: f64 = 160.0;
const MIN_HEIGHT: f64 = 144.0;
const MARGIN: f64 = 24.0;
// Of the screen's width and height.
const FIRST_SIZE: f64 = 0.2;

// Where the picture of a floating window is on the desktop.
#[derive(Clone, Copy, Debug)]
pub struct FloatingPlace(NSRect);

impl FloatingPlace {
    // The lower right corner of the screen that `window` is on. `ratio` is the width divided by the height.
    pub fn beside(window: &Window, ratio: f32) -> Option<Self> {
        let (screen, ratio) = (work_area(&*handle(window)?)?, f64::from(ratio));
        let wanted = (screen.size.width * FIRST_SIZE).min(screen.size.height * FIRST_SIZE * ratio);
        let size = fit(wanted, ratio, screen);
        let x = screen.origin.x + screen.size.width - MARGIN - size.width;
        Some(Self(NSRect { origin: NSPoint { x, y: screen.origin.y + MARGIN }, size }))
    }

    pub fn of(window: &Window) -> Option<Self> {
        let window = handle(window)?;
        Some(Self(window.contentRectForFrameRect(window.frame())))
    }

    // To be saved, as left, low, right and high.
    pub fn numbers(self) -> [i32; 4] {
        let NSRect { origin, size } = self.0;
        [origin.x, origin.y, origin.x + size.width, origin.y + size.height].map(|number| number.round() as i32)
    }

    // Nothing for a window without a size. It opens on the nearest screen if its own is gone.
    pub fn from_numbers([left, low, right, high]: [i32; 4]) -> Option<Self> {
        (left < right && low < high).then(|| {
            let [x, y, right, high] = [left, low, right, high].map(f64::from);
            Self(NSRect { origin: NSPoint { x, y }, size: NSSize { width: right - x, height: high - y } })
        })
    }
}

// Shows a hidden window above all others, without the focus. Resizing it keeps the shape of its picture.
pub fn float_window(window: &mut Window, ratio: f32, place: FloatingPlace) {
    let Some(window) = handle(window) else { return };
    window.setLevel(NSFloatingWindowLevel);
    window.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces | NSWindowCollectionBehavior::FullScreenAuxiliary,
    );
    set_ratio(&window, ratio.into());
    let place = work_area(&window).map_or(place.0, |screen| into_area(place.0, screen));
    set_frame_later(window.frameRectForContentRect(place), window);
}

pub fn set_floating_ratio(window: &Window, ratio: f32) {
    let Some(window) = handle(window) else { return };
    let ratio = f64::from(ratio);
    set_ratio(&window, ratio);
    let Some(screen) = work_area(&window) else { return };
    let old = window.contentRectForFrameRect(window.frame());
    // Keeps the area, and the corner that is next to the edge of the screen.
    let size = fit((old.size.width * old.size.height * ratio).sqrt(), ratio, screen);
    let keep_end = |at: f64, old: f64, new: f64, start: f64, room: f64| {
        if 2.0 * at + old > 2.0 * start + room { at + old - new } else { at }
    };
    let origin = NSPoint {
        x: keep_end(old.origin.x, old.size.width, size.width, screen.origin.x, screen.size.width),
        y: keep_end(old.origin.y, old.size.height, size.height, screen.origin.y, screen.size.height),
    };
    set_frame_later(window.frameRectForContentRect(into_area(NSRect { origin, size }, screen)), window);
}

// GPUI hears about the new size while it changes, which it can't handle while the window is borrowed.
fn set_frame_later(frame: NSRect, window: Retained<NSWindow>) {
    let Some(thread) = MainThreadMarker::new() else { return };
    let window = MainThreadBound::new(window, thread);
    DispatchQueue::main().exec_async(move || {
        let Some(thread) = MainThreadMarker::new() else { return };
        let window = window.get(thread);
        window.setFrame_display(frame, true);
        window.orderFrontRegardless();
    });
}

fn set_ratio(window: &NSWindow, ratio: f64) {
    window.setContentAspectRatio(NSSize { width: ratio, height: 1.0 });
    let width = MIN_WIDTH.max(MIN_HEIGHT * ratio);
    window.setContentMinSize(NSSize { width, height: width / ratio });
}

// The size closest to `width` that has room for the controls and isn't larger than the screen.
fn fit(width: f64, ratio: f64, screen: NSRect) -> NSSize {
    let smallest = MIN_WIDTH.max(MIN_HEIGHT * ratio);
    let largest = screen.size.width.min(screen.size.height * ratio);
    let width = width.max(smallest).min(largest).round();
    NSSize { width, height: (width / ratio).round() }
}
