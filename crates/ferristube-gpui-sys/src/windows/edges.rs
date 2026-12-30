use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::UI::WindowsAndMessaging::{
    WMSZ_BOTTOM, WMSZ_BOTTOMLEFT, WMSZ_LEFT, WMSZ_RIGHT, WMSZ_TOP, WMSZ_TOPLEFT, WMSZ_TOPRIGHT,
};

use super::geometry::{frame, work_area};
use crate::sizing::{Follow, Parts, Sizes};

pub(super) fn room(screen: &RECT) -> (f64, f64) {
    ((screen.right - screen.left).into(), (screen.bottom - screen.top).into())
}

// Answers `WM_SIZING`: changes `bounds`, which the window is about to get, and leaves the edges alone that nobody drags.
pub(super) fn keep_shape(window: HWND, edge: u32, bounds: &mut RECT, sizes: Sizes, old: Parts) {
    let (Some(frame), Some(screen)) = (frame(window), work_area(window)) else { return };
    let (across, down) = (frame.left + frame.right, frame.top + frame.bottom);
    let wanted = ((bounds.right - bounds.left - across).into(), (bounds.bottom - bounds.top - down).into());
    let follow = match edge {
        WMSZ_TOP | WMSZ_BOTTOM => Follow::Height,
        WMSZ_LEFT | WMSZ_RIGHT => Follow::Width,
        _ => Follow::Both,
    };
    let (width, height) = sizes.size(sizes.resized(follow, wanted, old, room(&screen)));
    let (width, height) = (width as i32 + across, height as i32 + down);
    if matches!(edge, WMSZ_LEFT | WMSZ_TOPLEFT | WMSZ_BOTTOMLEFT) {
        bounds.left = bounds.right - width;
    } else {
        bounds.right = bounds.left + width;
    }
    if matches!(edge, WMSZ_TOP | WMSZ_TOPLEFT | WMSZ_TOPRIGHT) {
        bounds.top = bounds.bottom - height;
    } else {
        bounds.bottom = bounds.top + height;
    }
}
