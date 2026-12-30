use gpui::{App, Pixels, Size, Window};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTONULL, MonitorFromRect};
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowPlacement, GetWindowRect, IsZoomed, MINMAXINFO, SET_WINDOW_POS_FLAGS, SW_SHOWMAXIMIZED, SW_SHOWNOACTIVATE,
    SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SetWindowPlacement, SetWindowPos, WINDOWPLACEMENT, WM_GETMINMAXINFO,
    WM_NCDESTROY,
};

use super::geometry::{area_of, frame, scale, work_area};
use super::on_top::handle;

const SUBCLASS: usize = 2;
// To the edges of the screen, in Windows' units.
const MARGIN: f32 = 16.0;

// How a window was before `reshape_window`.
#[derive(Clone, Copy)]
pub struct OldShape {
    place: RECT,
    placement: WINDOWPLACEMENT,
}

// Gives a window another size around the same middle, as far as its screen has room, and another lower limit.
pub fn reshape_window(window: &Window, size: Size<Pixels>, smallest: Size<Pixels>, cx: &App) -> Option<OldShape> {
    // Both are for what is inside, which can be larger or smaller than usual.
    let ui_scale = window.ui_scale();
    let (size, smallest) = (size.map(|side| side * ui_scale), smallest.map(|side| side * ui_scale));
    let window = handle(window)?;
    let old = OldShape::of(window)?;
    let limit = usize::from(f32::from(smallest.width) as u16) << 16 | usize::from(f32::from(smallest.height) as u16);
    // SAFETY: GPUI's window is alive while it's borrowed, and belongs to this thread. The number isn't a pointer.
    unsafe { SetWindowSubclass(window, Some(limit_size), SUBCLASS, limit) }.ok().ok()?;
    let (width, height) = (f32::from(size.width), f32::from(size.height));
    // GPUI hears about the new size while it changes, which it can't handle while the window is borrowed.
    cx.foreground_executor().spawn(async move { shape(window, &old, width, height) }).detach();
    Some(old)
}

impl OldShape {
    fn of(window: HWND) -> Option<Self> {
        let mut place = RECT::default();
        let mut placement = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        // SAFETY: both outlive the calls, and `placement` has its size filled in.
        unsafe {
            GetWindowRect(window, &mut place).ok()?;
            GetWindowPlacement(window, &mut placement).ok()?;
        }
        Some(Self { place, placement })
    }

    // Onto the nearest screen if the one it was on is gone.
    pub fn restore(self, window: &Window, cx: &App) {
        let Some(window) = handle(window) else { return };
        cx.foreground_executor().spawn(async move { self.put_back(window) }).detach();
    }

    fn put_back(self, window: HWND) {
        // SAFETY: this fails without harm if the window is gone by now.
        let _ = unsafe { RemoveWindowSubclass(window, Some(limit_size), SUBCLASS) };
        leave_maximized(window, self.placement.rcNormalPosition);
        let place = on_a_screen(self.place);
        // A screen with another scale changes the window's size, so it has to be there first.
        set_place(window, place, SWP_NOSIZE);
        if self.placement.showCmd == SW_SHOWMAXIMIZED.0 as u32 {
            set_placement(window, &self.placement);
        } else {
            set_place(window, place, SET_WINDOW_POS_FLAGS(0));
        }
    }
}

fn shape(window: HWND, old: &OldShape, width: f32, height: f32) {
    let Some(screen) = work_area(window) else { return };
    leave_maximized(window, old.placement.rcNormalPosition);
    let (Some(frame), scale) = (frame(window), scale(window)) else { return };
    let margin = (MARGIN * scale) as i32;
    let width = ((width * scale).round() as i32).min(screen.right - screen.left - 2 * margin);
    let height = ((height * scale).round() as i32).min(screen.bottom - screen.top - 2 * margin);
    let middle = ((old.place.left + old.place.right) / 2, (old.place.top + old.place.bottom) / 2);
    let left = (middle.0 - width / 2).min(screen.right - margin - width).max(screen.left + margin);
    let top = (middle.1 - height / 2).min(screen.bottom - margin - height).max(screen.top + margin);
    let place = RECT {
        left: left - frame.left,
        top: top - frame.top,
        right: left + width + frame.right,
        bottom: top + height + frame.bottom,
    };
    set_place(window, place, SWP_NOSIZE);
    set_place(window, place, SET_WINDOW_POS_FLAGS(0));
}

fn leave_maximized(window: HWND, normal: RECT) {
    // SAFETY: only asks for the state, and a window that is gone gives false.
    if unsafe { IsZoomed(window) }.as_bool() {
        set_placement(
            window,
            &WINDOWPLACEMENT {
                length: size_of::<WINDOWPLACEMENT>() as u32,
                showCmd: SW_SHOWNOACTIVATE.0 as u32,
                rcNormalPosition: normal,
                ..Default::default()
            },
        );
    }
}

fn on_a_screen(place: RECT) -> RECT {
    // SAFETY: `place` outlives both calls.
    let (own, nearest) =
        unsafe { (MonitorFromRect(&place, MONITOR_DEFAULTTONULL), MonitorFromRect(&place, MONITOR_DEFAULTTONEAREST)) };
    if !own.is_invalid() {
        return place;
    }
    let Some(screen) = area_of(nearest) else { return place };
    let width = (place.right - place.left).min(screen.right - screen.left);
    let height = (place.bottom - place.top).min(screen.bottom - screen.top);
    let left = place.left.min(screen.right - width).max(screen.left);
    let top = place.top.min(screen.bottom - height).max(screen.top);
    RECT { left, top, right: left + width, bottom: top + height }
}

fn set_place(window: HWND, place: RECT, flags: SET_WINDOW_POS_FLAGS) {
    let (width, height) = (place.right - place.left, place.bottom - place.top);
    let flags = flags | SWP_NOZORDER | SWP_NOACTIVATE;
    // SAFETY: this fails without harm if the window is gone by now.
    if let Err(error) = unsafe { SetWindowPos(window, None, place.left, place.top, width, height, flags) } {
        log::error!("the window didn't change its size: {error}");
    }
}

fn set_placement(window: HWND, placement: &WINDOWPLACEMENT) {
    // SAFETY: `placement` outlives the call, which fails without harm if the window is gone by now.
    if let Err(error) = unsafe { SetWindowPlacement(window, placement) } {
        log::error!("the window didn't change its state: {error}");
    }
}

unsafe extern "system" fn limit_size(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _: usize,
    limit: usize,
) -> LRESULT {
    // SAFETY: the message is passed on as it came.
    let result = unsafe { DefSubclassProc(window, message, wparam, lparam) };
    match message {
        WM_GETMINMAXINFO => {
            if let Some(frame) = frame(window) {
                let scale = scale(window);
                let (width, height) = ((limit >> 16) as f32 * scale, (limit & 0xffff) as f32 * scale);
                // SAFETY: Windows passes the limits with this message, to be changed here.
                let limits = unsafe { &mut *(lparam.0 as *mut MINMAXINFO) };
                limits.ptMinTrackSize.x = width as i32 + frame.left + frame.right;
                limits.ptMinTrackSize.y = height as i32 + frame.top + frame.bottom;
            }
        }
        WM_NCDESTROY => {
            // SAFETY: this is the window's last message.
            let _ = unsafe { RemoveWindowSubclass(window, Some(limit_size), SUBCLASS) };
        }
        _ => {}
    }
    result
}
