use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    ClientToScreen, GetMonitorInfoW, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{GetClientRect, GetWindowRect};

pub(super) fn scale(window: HWND) -> f32 {
    // SAFETY: only asks for a number, and a window that is gone gives 0.
    let dpi = unsafe { GetDpiForWindow(window) };
    if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 }
}

pub(super) fn work_area(window: HWND) -> Option<RECT> {
    // SAFETY: any window handle gives a screen with this flag.
    area_of(unsafe { MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST) })
}

pub(super) fn area_of(monitor: HMONITOR) -> Option<RECT> {
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    // SAFETY: `info` has its size filled in and outlives the call.
    unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool().then_some(info.rcWork)
}

// How far the free part of a screen begins from its corner, as with a taskbar on the left. Windows counts the saved
// places of windows from there.
pub(super) fn free_corner(monitor: HMONITOR) -> POINT {
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    // SAFETY: `info` has its size filled in and outlives the call.
    if !unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool() {
        return POINT::default();
    }
    POINT { x: info.rcWork.left - info.rcMonitor.left, y: info.rcWork.top - info.rcMonitor.top }
}

pub(super) fn display(window: HWND) -> Option<RECT> {
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    // SAFETY: `info` has its size filled in and outlives the call, and any window handle gives a screen with this flag.
    unsafe { GetMonitorInfoW(MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST), &mut info) }
        .as_bool()
        .then_some(info.rcMonitor)
}

pub(super) fn picture(window: HWND) -> Option<RECT> {
    let (mut size, mut origin) = (RECT::default(), POINT::default());
    // SAFETY: both outlive the calls.
    unsafe {
        GetClientRect(window, &mut size).ok()?;
        ClientToScreen(window, &mut origin).ok().ok()?;
    }
    Some(RECT { left: origin.x, top: origin.y, right: origin.x + size.right, bottom: origin.y + size.bottom })
}

// How far the window goes beyond its picture on each side. Windows doesn't draw that part, but resizes from it.
pub(super) fn frame(window: HWND) -> Option<RECT> {
    let (mut outer, inner) = (RECT::default(), picture(window)?);
    // SAFETY: `outer` outlives the call.
    unsafe { GetWindowRect(window, &mut outer) }.ok()?;
    Some(RECT {
        left: inner.left - outer.left,
        top: inner.top - outer.top,
        right: outer.right - inner.right,
        bottom: outer.bottom - inner.bottom,
    })
}
