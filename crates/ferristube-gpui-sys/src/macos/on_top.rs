use gpui::{App, Window};
use objc2::MainThreadMarker;
use objc2_app_kit::{NSApplication, NSFloatingWindowLevel, NSNormalWindowLevel};

use super::handle::handle;

pub fn can_stay_on_top(_: &Window) -> bool {
    true
}

pub fn keep_on_top(window: &Window, is_on_top: bool) {
    if let Some(window) = handle(window) {
        window.setLevel(if is_on_top { NSFloatingWindowLevel } else { NSNormalWindowLevel });
    }
}

// It may be hidden or in the Dock.
pub fn bring_to_front(window: &Window, cx: &App) {
    let Some(window) = handle(window) else { return };
    // GPUI hears about it while it happens, which it can't handle while the window is borrowed.
    let front = async move {
        if window.isMiniaturized() {
            window.deminiaturize(None);
        }
        window.makeKeyAndOrderFront(None);
        if let Some(thread) = MainThreadMarker::new() {
            #[expect(deprecated, reason = "what replaces it only asks, and needs macOS 14")]
            NSApplication::sharedApplication(thread).activateIgnoringOtherApps(true);
        }
    };
    cx.foreground_executor().spawn(front).detach();
}

// As with the window's own button, which can be answered with something else.
pub fn close_window(window: &mut Window, cx: &App) {
    let Some(window) = handle(window) else { return };
    cx.foreground_executor().spawn(async move { window.performClose(None) }).detach();
}

pub fn hide_window(window: &Window, cx: &App) {
    let Some(window) = handle(window) else { return };
    cx.foreground_executor().spawn(async move { window.orderOut(None) }).detach();
}

// One in the Dock isn't.
pub fn is_window_hidden(window: &Window) -> bool {
    handle(window).is_some_and(|window| !window.isVisible() && !window.isMiniaturized())
}
