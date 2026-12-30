use gpui::Window;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONEAREST, MonitorFromRect};
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GWL_STYLE, GetWindowLongPtrW, HWND_TOPMOST, PostMessageW, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER,
    SWP_SHOWWINDOW, SetWindowLongPtrW, SetWindowPos, WM_APP, WM_NCDESTROY, WM_SIZING, WMSZ_BOTTOM, WMSZ_BOTTOMLEFT,
    WMSZ_LEFT, WMSZ_RIGHT, WMSZ_TOP, WMSZ_TOPLEFT, WMSZ_TOPRIGHT, WS_EX_APPWINDOW, WS_EX_TOOLWINDOW, WS_MAXIMIZEBOX,
};

use super::geometry::{area_of, frame, picture, scale, work_area};
use super::on_top::handle;

const SUBCLASS: usize = 1;
const SHOW: u32 = WM_APP + 1;
const RESHAPE: u32 = WM_APP + 2;
// In Windows' units, which are pixels at 100%.
const MIN_WIDTH: f32 = 160.0;
const MIN_HEIGHT: f32 = 144.0;
const MARGIN: f32 = 24.0;
// Of the screen's width and height.
const FIRST_SIZE: f32 = 0.2;

// Where the picture of a floating window is, in the screens' own pixels.
#[derive(Clone, Copy, Debug)]
pub struct FloatingPlace(RECT);

struct Floating {
    ratio: f32,
    place: RECT,
    // What the person made it, in Windows' units. A picture of another shape can need less of the screen for a while.
    area: Option<f32>,
}

impl FloatingPlace {
    // The lower right corner of the screen that `window` is on. `ratio` is the width divided by the height.
    pub fn beside(window: &Window, ratio: f32) -> Option<Self> {
        let window = handle(window)?;
        let screen = work_area(window)?;
        let scale = scale(window);
        let (width, height) = (screen.right - screen.left, screen.bottom - screen.top);
        let wanted = (width as f32 * FIRST_SIZE).min(height as f32 * FIRST_SIZE * ratio);
        let size = fit(wanted, ratio, scale, &screen);
        let margin = (MARGIN * scale) as i32;
        let (right, bottom) = (screen.right - margin, screen.bottom - margin);
        Some(Self(RECT { left: right - size.0, top: bottom - size.1, right, bottom }))
    }

    pub fn of(window: &Window) -> Option<Self> {
        picture(handle(window)?).map(Self)
    }
}

// Shows a hidden window above all others, without the focus and without a button in the taskbar. Resizing it keeps
// the shape of its picture.
pub fn float_window(window: &mut Window, ratio: f32, place: FloatingPlace) {
    let Some(window) = handle(window) else { return };
    let floating = Box::new(Floating { ratio, place: place.0, area: None });
    // SAFETY: GPUI's window is alive while it's borrowed, and belongs to this thread. The window procedure frees
    // `floating` when the window is destroyed.
    unsafe {
        let style = GetWindowLongPtrW(window, GWL_STYLE);
        SetWindowLongPtrW(window, GWL_STYLE, style & !(WS_MAXIMIZEBOX.0 as isize));
        let style = GetWindowLongPtrW(window, GWL_EXSTYLE);
        let style = (style & !(WS_EX_APPWINDOW.0 as isize)) | WS_EX_TOOLWINDOW.0 as isize;
        SetWindowLongPtrW(window, GWL_EXSTYLE, style);
        let floating = Box::into_raw(floating);
        if !SetWindowSubclass(window, Some(procedure), SUBCLASS, floating as usize).as_bool() {
            drop(Box::from_raw(floating));
        }
    }
    post(window, SHOW, 0);
}

pub fn set_floating_ratio(window: &Window, ratio: f32) {
    if let Some(window) = handle(window) {
        post(window, RESHAPE, ratio.to_bits() as usize);
    }
}

// GPUI can't handle a window that changes its size while it's borrowed, so that happens in a message of its own.
fn post(window: HWND, message: u32, value: usize) {
    // SAFETY: the message carries no pointer.
    if let Err(error) = unsafe { PostMessageW(Some(window), message, WPARAM(value), LPARAM(0)) } {
        log::error!("the floating window didn't get its size: {error}");
    }
}

unsafe extern "system" fn procedure(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _: usize,
    floating: usize,
) -> LRESULT {
    let floating = floating as *mut Floating;
    match message {
        SHOW => {
            // SAFETY: `floating` lives until the window is destroyed, and nothing else holds a reference to it.
            show(window, unsafe { &mut *floating });
            LRESULT(0)
        }
        RESHAPE => {
            let ratio = f32::from_bits(wparam.0 as u32);
            // SAFETY: as above.
            let floating = unsafe { &mut *floating };
            floating.ratio = ratio;
            if let Some(place) = picture(window).and_then(|place| shaped(window, place, floating)) {
                set_picture(window, place);
            }
            LRESULT(0)
        }
        WM_SIZING => {
            // SAFETY: as above. Windows passes the rectangle that the window is about to get, to be changed here.
            let (floating, bounds) = unsafe { (&mut *floating, &mut *(lparam.0 as *mut RECT)) };
            floating.area = None;
            keep_ratio(window, wparam.0 as u32, bounds, floating.ratio);
            LRESULT(1)
        }
        WM_NCDESTROY => {
            // SAFETY: this is the window's last message, so nothing uses `floating` after it.
            unsafe {
                let _ = RemoveWindowSubclass(window, Some(procedure), SUBCLASS);
                drop(Box::from_raw(floating));
                DefSubclassProc(window, message, wparam, lparam)
            }
        }
        // SAFETY: the message is passed on as it came.
        _ => unsafe { DefSubclassProc(window, message, wparam, lparam) },
    }
}

fn show(window: HWND, floating: &mut Floating) {
    let place = floating.place;
    // SAFETY: the window belongs to this thread and is alive while it gets messages.
    unsafe {
        // A screen with another scale changes the window's size and frame, so it has to be there first.
        let flags = SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
        let _ = SetWindowPos(window, None, place.left, place.top, 0, 0, flags);
    }
    // The last window may have closed while it showed a picture of another shape.
    set_picture(window, shaped(window, place, floating).unwrap_or(place));
}

// Keeps the area, and the corner that is next to the edge of the screen.
fn shaped(window: HWND, old: RECT, floating: &mut Floating) -> Option<RECT> {
    let screen = work_area(window)?;
    let (ratio, scale) = (floating.ratio, scale(window));
    let now = (old.right - old.left) as f32 * (old.bottom - old.top) as f32 / (scale * scale);
    let area = *floating.area.get_or_insert(now) * scale * scale;
    let (width, height) = fit((area * ratio).sqrt(), ratio, scale, &screen);
    let mut new = old;
    if old.left + old.right > screen.left + screen.right {
        new.left = old.right - width;
    } else {
        new.right = old.left + width;
    }
    if old.top + old.bottom > screen.top + screen.bottom {
        new.top = old.bottom - height;
    } else {
        new.bottom = old.top + height;
    }
    Some(new)
}

fn set_picture(window: HWND, place: RECT) {
    // SAFETY: `place` outlives the call.
    let monitor = unsafe { MonitorFromRect(&place, MONITOR_DEFAULTTONEAREST) };
    let screen = area_of(monitor).unwrap_or(place);
    let (width, height) = (place.right - place.left, place.bottom - place.top);
    let left = place.left.min(screen.right - width).max(screen.left);
    let top = place.top.min(screen.bottom - height).max(screen.top);
    let Some(frame) = frame(window) else { return };
    // SAFETY: the window belongs to this thread and is alive while it gets messages.
    let result = unsafe {
        SetWindowPos(
            window,
            Some(HWND_TOPMOST),
            left - frame.left,
            top - frame.top,
            width + frame.left + frame.right,
            height + frame.top + frame.bottom,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        )
    };
    if let Err(error) = result {
        log::error!("the floating window didn't move: {error}");
    }
}

fn keep_ratio(window: HWND, edge: u32, bounds: &mut RECT, ratio: f32) {
    let (Some(frame), Some(screen)) = (frame(window), work_area(window)) else { return };
    let (across, down) = (frame.left + frame.right, frame.top + frame.bottom);
    let width = (bounds.right - bounds.left - across) as f32;
    let by_height = (bounds.bottom - bounds.top - down) as f32 * ratio;
    let wanted = match edge {
        WMSZ_TOP | WMSZ_BOTTOM => by_height,
        WMSZ_LEFT | WMSZ_RIGHT => width,
        _ => width.max(by_height),
    };
    let (width, height) = fit(wanted, ratio, scale(window), &screen);
    if matches!(edge, WMSZ_LEFT | WMSZ_TOPLEFT | WMSZ_BOTTOMLEFT) {
        bounds.left = bounds.right - width - across;
    } else {
        bounds.right = bounds.left + width + across;
    }
    if matches!(edge, WMSZ_TOP | WMSZ_TOPLEFT | WMSZ_TOPRIGHT) {
        bounds.top = bounds.bottom - height - down;
    } else {
        bounds.bottom = bounds.top + height + down;
    }
}

// The size closest to `width` that has room for the controls and isn't larger than the screen.
fn fit(width: f32, ratio: f32, scale: f32, screen: &RECT) -> (i32, i32) {
    let smallest = (MIN_WIDTH * scale).max(MIN_HEIGHT * scale * ratio);
    let largest = ((screen.right - screen.left) as f32).min((screen.bottom - screen.top) as f32 * ratio);
    let width = width.max(smallest).min(largest);
    (width.round() as i32, (width / ratio).round() as i32)
}
