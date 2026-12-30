use gpui::{App, Window};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    HWND_NOTOPMOST, HWND_TOPMOST, IsIconic, IsWindowVisible, PostMessageW, SW_HIDE, SW_RESTORE, SW_SHOW,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetForegroundWindow, SetWindowPos, ShowWindow, WM_CLOSE,
};

pub fn can_stay_on_top(_: &Window) -> bool {
    true
}

pub fn keep_on_top(window: &Window, is_on_top: bool) {
    let Some(window) = handle(window) else { return };
    let above = if is_on_top { HWND_TOPMOST } else { HWND_NOTOPMOST };
    // SAFETY: GPUI's window is alive while it's borrowed, and the flags leave its place and size alone.
    let _ = unsafe { SetWindowPos(window, Some(above), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
}

// It may be hidden or minimized. Windows only allows this right after a click or a key press in one of the program's windows.
pub fn bring_to_front(window: &Window, cx: &App) {
    let Some(window) = handle(window) else { return };
    // GPUI hears about both while they happen, which it can't handle while the window is borrowed.
    let front = async move {
        // SAFETY: these fail without harm if the window is gone by now.
        unsafe {
            if IsIconic(window).as_bool() {
                let _ = ShowWindow(window, SW_RESTORE);
            } else if !IsWindowVisible(window).as_bool() {
                let _ = ShowWindow(window, SW_SHOW);
            }
            let _ = SetForegroundWindow(window);
        }
    };
    cx.foreground_executor().spawn(front).detach();
}

// As with the window's own button, which can be answered with something else.
pub fn close_window(window: &mut Window, _: &App) {
    let Some(window) = handle(window) else { return };
    // SAFETY: the message carries no pointer, and this fails without harm if the window is gone.
    let _ = unsafe { PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0)) };
}

// Also takes its button off the taskbar.
pub fn hide_window(window: &Window, cx: &App) {
    let Some(window) = handle(window) else { return };
    let hide = async move {
        // SAFETY: this fails without harm if the window is gone by now.
        let _ = unsafe { ShowWindow(window, SW_HIDE) };
    };
    cx.foreground_executor().spawn(hide).detach();
}

// A minimized window isn't.
pub fn is_window_hidden(window: &Window) -> bool {
    // SAFETY: GPUI's window is alive while it's borrowed.
    handle(window).is_some_and(|window| !unsafe { IsWindowVisible(window) }.as_bool())
}

pub(super) fn handle(window: &Window) -> Option<HWND> {
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(HWND(handle.hwnd.get() as *mut _)),
        _ => None,
    }
}
