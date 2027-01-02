use gpui::{App, Pixels, Size, Window};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONEAREST, MonitorFromRect};
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowPlacement, GetWindowRect, IsZoomed, MINMAXINFO, SW_HIDE, SW_SHOW, SW_SHOWMAXIMIZED, SW_SHOWNOACTIVATE,
    SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SendMessageW, SetWindowPlacement, SetWindowPos, ShowWindow,
    WINDOWPLACEMENT, WM_GETMINMAXINFO, WM_NCDESTROY, WPF_RESTORETOMAXIMIZED,
};

use super::geometry::{area_of, frame, free_corner, scale, work_area};
use super::on_top::handle;

const SUBCLASS: usize = 3;
// How much of a window's bar has to be on a screen so that somebody can take hold of it, in pixels.
const BAR: i32 = 32;
const GRIP: i32 = 160;

// Where a window is, in Windows' own units, and where it goes back to when it isn't maximized any more.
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
        let placement = placement(handle(window)?)?;
        let RECT { left, top, right, bottom } = placement.rcNormalPosition;
        let is_maximized = placement.showCmd == SW_SHOWMAXIMIZED.0 as u32
            || (placement.flags & WPF_RESTORETOMAXIMIZED) == WPF_RESTORETOMAXIMIZED;
        Some(Self { left, top, right, bottom, is_maximized })
    }
}

// For a window that opened hidden. Windows moves it onto a screen if the one it was on is gone.
pub fn show_window(window: &mut Window, place: Option<WindowPlace>, maximizes: bool, showing: Showing, cx: &App) {
    let Some(window) = handle(window) else { return };
    // GPUI hears about the new size while it changes, which it can't handle while the window is borrowed.
    cx.foreground_executor().spawn(async move { show(window, place, maximizes, showing) }).detach();
}

fn show(window: HWND, place: Option<WindowPlace>, maximizes: bool, showing: Showing) {
    let Some(mut placement) = placement(window) else { return };
    if let Some(place) = place {
        let RECT { left, top, right, bottom } = in_reach(place);
        // A screen with another scale changes the window's size, so it has to be there first.
        // SAFETY: this fails without harm if the window is gone by now.
        let _ = unsafe { SetWindowPos(window, None, left, top, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE) };
        placement.rcNormalPosition = RECT { left, top, right, bottom };
    }
    let is_maximized = maximizes || place.is_some_and(|place| place.is_maximized);
    placement.showCmd = match showing {
        Showing::Hidden => SW_HIDE,
        _ if is_maximized => SW_SHOWMAXIMIZED,
        Showing::Behind => SW_SHOWNOACTIVATE,
        Showing::Usual => SW_SHOW,
    }
    .0 as u32;
    if showing == Showing::Hidden && is_maximized {
        placement.flags |= WPF_RESTORETOMAXIMIZED;
    }
    // SAFETY: `placement` outlives the call, which fails without harm if the window is gone by now.
    if let Err(error) = unsafe { SetWindowPlacement(window, &placement) } {
        log::error!("the window didn't get its place: {error}");
        if showing != Showing::Hidden {
            // SAFETY: as above.
            let _ = unsafe { ShowWindow(window, SW_SHOW) };
        }
    }
}

// Windows only helps a window that is off every screen. This is also for one whose bar can't be reached, or that is
// larger than its screen is by now.
fn in_reach(WindowPlace { left, top, right, bottom, .. }: WindowPlace) -> RECT {
    let saved = RECT { left, top, right, bottom };
    // SAFETY: `saved` outlives the call, and there is always a nearest screen.
    let monitor = unsafe { MonitorFromRect(&saved, MONITOR_DEFAULTTONEAREST) };
    let Some(screen) = area_of(monitor) else { return saved };
    let corner = free_corner(monitor);
    let (width, height) = (right - left, bottom - top);
    let (left, top) = (left + corner.x, top + corner.y);
    let is_reached = (screen.top - BAR / 2..=screen.bottom - BAR).contains(&top)
        && left + width - GRIP >= screen.left
        && left + GRIP <= screen.right;
    let (across, down) = (width.min(screen.right - screen.left), height.min(screen.bottom - screen.top));
    if is_reached && (across, down) == (width, height) {
        return saved;
    }
    let left = left.min(screen.right - across).max(screen.left) - corner.x;
    let top = top.min(screen.bottom - down).max(screen.top) - corner.y;
    RECT { left, top, right: left + across, bottom: top + down }
}

fn placement(window: HWND) -> Option<WINDOWPLACEMENT> {
    let mut placement = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
    // SAFETY: `placement` has its size filled in and outlives the call.
    unsafe { GetWindowPlacement(window, &mut placement) }.ok()?;
    Some(placement)
}

// What people can't make the window smaller than, on top of what GPUI was told when it opened. A window that is
// smaller now grows, as far as its screen has room.
pub fn set_smallest_size(window: &Window, smallest: Size<Pixels>, cx: &App) {
    let Some(window) = handle(window) else { return };
    let (width, height) = (f32::from(smallest.width), f32::from(smallest.height));
    let limit = usize::from(width.ceil() as u16) << 16 | usize::from(height.ceil() as u16);
    // SAFETY: GPUI's window is alive while it's borrowed, and belongs to this thread. The number isn't a pointer.
    if !unsafe { SetWindowSubclass(window, Some(limit_size), SUBCLASS, limit) }.as_bool() {
        log::warn!("the window didn't get its smallest size");
    }
    // As above, GPUI can't hear about it now.
    cx.foreground_executor().spawn(async move { grow(window) }).detach();
}

// The size of the screen that the window is on, without the taskbar, in Windows' units.
pub fn screen_room(window: &Window) -> Option<(f32, f32)> {
    let window = handle(window)?;
    let (screen, scale) = (work_area(window)?, scale(window));
    Some(((screen.right - screen.left) as f32 / scale, (screen.bottom - screen.top) as f32 / scale))
}

fn grow(window: HWND) {
    let mut limits = MINMAXINFO::default();
    let mut now = RECT::default();
    // SAFETY: both outlive the calls, which only read and fail without harm if the window is gone by now.
    let is_maximized = unsafe {
        SendMessageW(window, WM_GETMINMAXINFO, None, Some(LPARAM((&raw mut limits) as isize)));
        if GetWindowRect(window, &mut now).is_err() {
            return;
        }
        IsZoomed(window).as_bool()
    };
    let (width, height) = (now.right - now.left, now.bottom - now.top);
    let (across, down) = (width.max(limits.ptMinTrackSize.x), height.max(limits.ptMinTrackSize.y));
    let Some(screen) = work_area(window) else { return };
    if is_maximized || (across, down) == (width, height) {
        return;
    }
    let left = now.left.min(screen.right - across).max(screen.left);
    let top = now.top.min(screen.bottom - down).max(screen.top);
    // SAFETY: this fails without harm if the window is gone by now.
    let result = unsafe { SetWindowPos(window, None, left, top, across, down, SWP_NOZORDER | SWP_NOACTIVATE) };
    if let Err(error) = result {
        log::error!("the window didn't grow: {error}");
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
            if let (Some(frame), Some(screen)) = (frame(window), work_area(window)) {
                let scale = scale(window);
                let width = ((limit >> 16) as f32 * scale) as i32;
                let height = ((limit & 0xffff) as f32 * scale) as i32;
                // SAFETY: Windows passes the limits with this message, to be changed here.
                let limits = unsafe { &mut *(lparam.0 as *mut MINMAXINFO) };
                limits.ptMinTrackSize.x = width.min(screen.right - screen.left) + frame.left + frame.right;
                limits.ptMinTrackSize.y = height.min(screen.bottom - screen.top) + frame.top + frame.bottom;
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
