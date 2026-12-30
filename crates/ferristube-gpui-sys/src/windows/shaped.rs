use std::cell::Cell;

use gpui::{App, Window};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{RDW_INVALIDATE, RDW_UPDATENOW, RedrawWindow};
use windows::Win32::UI::Shell::{DefSubclassProc, GetWindowSubclass, RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowPlacement, GetWindowRect, IsIconic, IsZoomed, MINMAXINFO, SET_WINDOW_POS_FLAGS, SWP_NOACTIVATE,
    SWP_NOCOPYBITS, SWP_NOZORDER, SetWindowPos, WINDOWPLACEMENT, WM_ENTERSIZEMOVE, WM_EXITSIZEMOVE, WM_GETMINMAXINFO,
    WM_NCDESTROY, WM_SIZING,
};

use super::edges::{keep_shape, room};
use super::geometry::{frame, picture, scale, work_area};
use super::on_top::handle;
use crate::sizing::{Follow, Parts, Sizes, widened};
use crate::{Shape, Side, Standing, Widths};

const SUBCLASS: usize = 2;

// A window that keeps its shape while people resize it, until `let_go`.
#[derive(Clone, Copy)]
struct Shaped {
    // As all lengths here, in Windows' units.
    shape: Shape,
    beside: Option<Beside>,
    // What it had when somebody took hold of it.
    held: Option<Parts>,
    is_placed: bool,
}

#[derive(Clone, Copy)]
struct Beside {
    side: Side,
    widths: Widths,
    old_place: RECT,
    place: RECT,
}

impl Shaped {
    fn sizes(&self, window: HWND) -> Sizes {
        let scale = scale(window);
        Sizes::new(self.shape.scaled(scale), self.beside.map(|beside| beside.widths.scaled(scale)))
    }
}

pub(super) fn hold(window: HWND, shape: Shape) -> Option<()> {
    let shaped = Shaped { shape, beside: None, held: None, is_placed: false };
    if let Some(cell) = shaped_of(window) {
        cell.set(shaped);
        return Some(());
    }
    let shaped = Box::into_raw(Box::new(Cell::new(shaped)));
    // SAFETY: the window belongs to this thread. `let_go` or the window's last message frees `shaped`.
    unsafe {
        if !SetWindowSubclass(window, Some(procedure), SUBCLASS, shaped as usize).as_bool() {
            drop(Box::from_raw(shaped));
            return None;
        }
    }
    Some(())
}

pub(super) fn let_go(window: HWND) {
    let Some(shaped) = shaped_of(window).map(|shaped| (&raw const *shaped).cast_mut()) else { return };
    // SAFETY: `shaped` came from a box, and nothing finds it any more once the procedure is gone.
    unsafe {
        if RemoveWindowSubclass(window, Some(procedure), SUBCLASS).as_bool() {
            drop(Box::from_raw(shaped));
        }
    }
}

// Where a window with this height, all of it, is around the middle of `old`, at least `margin` away from the screen's
// edges. From then on it counts as placed.
pub(super) fn place_around(window: HWND, height: f32, old: &RECT, margin: f32) -> Option<RECT> {
    let shaped = shaped_of(window)?;
    let (frame, screen, scale) = (frame(window)?, work_area(window)?, scale(window));
    let margin = (margin * scale) as i32;
    let sizes = shaped.get().sizes(window);
    let (across, down) = room(&screen);
    let room = (across - f64::from(2 * margin), down - f64::from(2 * margin));
    let nothing = Parts { picture: 0.0, beside: 0.0 };
    let (width, height) = sizes.size(sizes.resized(Follow::Height, (0.0, f64::from(height * scale)), nothing, room));
    let (width, height) = (width as i32, height as i32);
    let middle = ((old.left + old.right) / 2, (old.top + old.bottom) / 2);
    let left = (middle.0 - width / 2).min(screen.right - margin - width).max(screen.left + margin);
    let top = (middle.1 - height / 2).min(screen.bottom - margin - height).max(screen.top + margin);
    shaped.set(Shaped { is_placed: true, ..shaped.get() });
    Some(RECT {
        left: left - frame.left,
        top: top - frame.top,
        right: left + width + frame.right,
        bottom: top + height + frame.bottom,
    })
}

pub fn has_own_shape(window: &Window) -> bool {
    handle(window).is_some_and(|window| shaped_of(window).is_some())
}

pub fn standing(window: &Window) -> Standing {
    let Some(window) = handle(window) else { return Standing::Fixed };
    let Some(shaped) = shaped_of(window).map(Cell::get) else { return Standing::Fixed };
    match shaped.held {
        _ if !shaped.is_placed || is_fixed(window) => Standing::Fixed,
        Some(_) => Standing::Held,
        None => Standing::Free,
    }
}

// Makes the window wider for something beside its picture, and says on which side that is. Nothing if the screen has no
// room for it.
pub fn widen_window(window: &Window, widths: Widths, first: Side, cx: &App) -> Option<Side> {
    if standing(window) != Standing::Free {
        return None;
    }
    let widths = widths.scaled(window.ui_scale());
    let window = handle(window)?;
    let shaped = shaped_of(window)?;
    let (frame, screen, inner, old_place) = (frame(window)?, work_area(window)?, picture(window)?, outer(window)?);
    let (side, (left, right)) = widened(
        (inner.left.into(), inner.right.into()),
        (screen.left.into(), screen.right.into()),
        widths.scaled(scale(window)),
        first,
    )?;
    let place = RECT { left: left as i32 - frame.left, right: right as i32 + frame.right, ..old_place };
    shaped.set(Shaped { beside: Some(Beside { side, widths, old_place, place }), ..shaped.get() });
    move_later(window, place, cx);
    Some(side)
}

// The picture stays where it is, unless it had to make room before and nobody moved the window since.
pub fn narrow_window(window: &Window, cx: &App) {
    let Some(window) = handle(window) else { return };
    let Some(shaped) = shaped_of(window) else { return };
    let (sizes, now) = (shaped.get().sizes(window), shaped.get());
    let Some(beside) = now.beside else { return };
    shaped.set(Shaped { beside: None, ..now });
    let (Some(mut place), Some(inner)) = (outer(window), picture(window)) else { return };
    let wide = sizes.parts((inner.right - inner.left).into(), (inner.bottom - inner.top).into()).beside as i32;
    match beside.side {
        _ if place == beside.place => place = beside.old_place,
        Side::Left => place.left += wide,
        Side::Right => place.right -= wide,
    }
    move_later(window, place, cx);
}

// For when what is inside gets another scale. The window keeps its height.
pub fn change_shape(window: &Window, shape: Shape, cx: &App) {
    let ui_scale = window.ui_scale();
    let Some(window) = handle(window) else { return };
    let Some(shaped) = shaped_of(window) else { return };
    shaped.set(Shaped { shape: shape.scaled(ui_scale), ..shaped.get() });
    let (Some(mut place), Some(inner), Some(frame), Some(screen)) =
        (outer(window), picture(window), frame(window), work_area(window))
    else {
        return;
    };
    if is_fixed(window) {
        return;
    }
    let sizes = shaped.get().sizes(window);
    let now = ((inner.right - inner.left).into(), (inner.bottom - inner.top).into());
    let parts = sizes.resized(Follow::Height, now, sizes.parts(now.0, now.1), room(&screen));
    let (width, height) = sizes.size(parts);
    place.right = place.left + frame.left + width as i32 + frame.right;
    place.bottom = place.top + frame.top + height as i32 + frame.bottom;
    move_later(window, place, cx);
}

// A window that is snapped still has the size in mind that it goes back to.
fn is_fixed(window: HWND) -> bool {
    let mut placement = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
    // SAFETY: `placement` has its size filled in and outlives the call. The others only ask for the state.
    let is_known = unsafe {
        if IsZoomed(window).as_bool() || IsIconic(window).as_bool() {
            return true;
        }
        GetWindowPlacement(window, &mut placement).is_ok()
    };
    let size = |place: RECT| (place.right - place.left, place.bottom - place.top);
    !is_known || outer(window).is_none_or(|place| size(place) != size(placement.rcNormalPosition))
}

fn outer(window: HWND) -> Option<RECT> {
    let mut place = RECT::default();
    // SAFETY: `place` outlives the call.
    unsafe { GetWindowRect(window, &mut place) }.ok()?;
    Some(place)
}

// GPUI hears about the new size while it changes, which it can't handle while the window is borrowed.
fn move_later(window: HWND, place: RECT, cx: &App) {
    let move_now = async move {
        set_place(window, place, SWP_NOCOPYBITS);
        // What is inside moves within the window. Waiting for the next frame would show it at the wrong place.
        // SAFETY: this fails without harm if the window is gone by now.
        let _ = unsafe { RedrawWindow(Some(window), None, None, RDW_INVALIDATE | RDW_UPDATENOW) };
    };
    cx.foreground_executor().spawn(move_now).detach();
}

pub(super) fn set_place(window: HWND, place: RECT, flags: SET_WINDOW_POS_FLAGS) {
    let (width, height) = (place.right - place.left, place.bottom - place.top);
    let flags = flags | SWP_NOZORDER | SWP_NOACTIVATE;
    // SAFETY: this fails without harm if the window is gone by now.
    if let Err(error) = unsafe { SetWindowPos(window, None, place.left, place.top, width, height, flags) } {
        log::error!("the window didn't change its size: {error}");
    }
}

fn shaped_of<'a>(window: HWND) -> Option<&'a Cell<Shaped>> {
    let mut shaped = 0;
    // SAFETY: `shaped` outlives the call, and is what `hold` made. It lives until `let_go` or the window's last
    // message, and both only happen on this thread, while nobody here waits for anything with the reference in hand.
    unsafe {
        GetWindowSubclass(window, Some(procedure), SUBCLASS, Some(&mut shaped))
            .as_bool()
            .then(|| &*(shaped as *const Cell<Shaped>))
    }
}

unsafe extern "system" fn procedure(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _: usize,
    shaped: usize,
) -> LRESULT {
    let shaped = shaped as *const Cell<Shaped>;
    // SAFETY: the message is passed on as it came.
    let pass_on = || unsafe { DefSubclassProc(window, message, wparam, lparam) };
    match message {
        WM_SIZING => {
            // SAFETY: `shaped` lives until the subclass is gone. Windows passes the rectangle that the window is about
            // to get, to be changed here.
            let (shaped, bounds) = unsafe { ((*shaped).get(), &mut *(lparam.0 as *mut RECT)) };
            let sizes = shaped.sizes(window);
            let old = shaped.held.or_else(|| parts(window, sizes));
            if let Some(old) = old {
                keep_shape(window, wparam.0 as u32, bounds, sizes, old);
            }
            LRESULT(1)
        }
        WM_ENTERSIZEMOVE | WM_EXITSIZEMOVE => {
            // SAFETY: as above.
            let shaped = unsafe { &*shaped };
            let is_held = message == WM_ENTERSIZEMOVE;
            let held = if is_held { parts(window, shaped.get().sizes(window)) } else { None };
            shaped.set(Shaped { held, ..shaped.get() });
            pass_on()
        }
        WM_GETMINMAXINFO => {
            // SAFETY: as above.
            let sizes = unsafe { (*shaped).get() }.sizes(window);
            let result = pass_on();
            if let (Some(frame), Some(screen)) = (frame(window), work_area(window)) {
                let (width, height) = sizes.smallest(room(&screen));
                // SAFETY: Windows passes the limits with this message, to be changed here.
                let limits = unsafe { &mut *(lparam.0 as *mut MINMAXINFO) };
                limits.ptMinTrackSize.x = width as i32 + frame.left + frame.right;
                limits.ptMinTrackSize.y = height as i32 + frame.top + frame.bottom;
            }
            result
        }
        WM_NCDESTROY => {
            let_go(window);
            pass_on()
        }
        _ => pass_on(),
    }
}

fn parts(window: HWND, sizes: Sizes) -> Option<Parts> {
    let inner = picture(window)?;
    Some(sizes.parts((inner.right - inner.left).into(), (inner.bottom - inner.top).into()))
}
