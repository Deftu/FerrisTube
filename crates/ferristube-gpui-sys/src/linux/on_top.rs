use anyhow::Result;
use gpui::{App, Window};
use gpui_platform_linux::{
    close_window as close_on_wayland, is_window_hidden as is_hidden_on_wayland, set_window_hidden,
};

use super::x11::{self, ask_to_close, is_hidden, keep_above, raw, set_hidden};

// Wayland leaves this to the person.
pub fn can_stay_on_top(window: &Window) -> bool {
    x11::id(window).is_some()
}

pub fn keep_on_top(window: &Window, is_on_top: bool) {
    if let Some(window) = x11::id(window) {
        note("the window doesn't stay above the others", keep_above(window, is_on_top));
    }
}

pub fn bring_to_front(window: &Window, _: &App) {
    show(window, true);
    window.activate_window();
}

// As with the window's own button, which can be answered with something else.
pub fn close_window(window: &mut Window, _: &App) {
    close(window);
}

pub(super) fn close(window: &mut Window) {
    if let Some(id) = x11::id(window) {
        note("closing the window", ask_to_close(id));
    } else if !raw(window).is_some_and(close_on_wayland) {
        window.remove_window();
    }
}

// Also takes it off the taskbar.
pub fn hide_window(window: &Window, _: &App) {
    show(window, false);
}

pub(super) fn show(window: &Window, is_shown: bool) {
    if let Some(id) = x11::id(window) {
        note("hiding or showing the window", set_hidden(id, !is_shown));
    } else if let Some(window) = raw(window) {
        set_window_hidden(window, !is_shown);
    }
}

// A minimized window isn't.
pub fn is_window_hidden(window: &Window) -> bool {
    match x11::id(window) {
        Some(id) => is_hidden(id),
        None => raw(window).and_then(is_hidden_on_wayland).unwrap_or(false),
    }
}

fn note(what: &str, done: Result<()>) {
    if let Err(error) = done {
        log::warn!("{what}: {error:#}");
    }
}
