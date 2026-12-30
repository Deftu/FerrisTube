// Written for FerrisTube. See PATCHES.md.
//! What programs can do with a window beyond GPUI's own functions. A window is named by its raw
//! handle, and all of it belongs to the thread that runs the windows.

use std::{
    cell::{Cell, RefCell},
    sync::{Mutex, PoisonError},
};

use gpui::{MouseButton, WindowButtonLayout};
use raw_window_handle::RawWindowHandle;

use super::wayland::WaylandWindowStatePtr;

thread_local! {
    static BUTTONS: Cell<Option<WindowButtonLayout>> = const { Cell::new(None) };
    static WINDOWS: RefCell<Vec<WaylandWindowStatePtr>> = const { RefCell::new(Vec::new()) };
}

// From the thread that listens to the desktop's settings.
static CLICKS: Mutex<[Option<TitleClick>; 3]> = Mutex::new([None; 3]);

/// What the desktop does for a click on a title bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TitleClick {
    /// Makes the window as large as the screen, or as it was before.
    Maximize,
    /// Takes the window off the screen until it's picked again.
    Minimize,
    /// Shows the desktop's menu for the window.
    Menu,
    /// Nothing, or something that no program can ask for.
    Nothing,
}

/// For a double click with the left button, or one click with another. As in GNOME if the desktop
/// doesn't say.
pub fn title_click(button: MouseButton) -> TitleClick {
    let Some((at, usual)) = click_place(button) else { return TitleClick::Nothing };
    CLICKS.lock().unwrap_or_else(PoisonError::into_inner)[at].unwrap_or(usual)
}

fn click_place(button: MouseButton) -> Option<(usize, TitleClick)> {
    match button {
        MouseButton::Left => Some((0, TitleClick::Maximize)),
        MouseButton::Middle => Some((1, TitleClick::Nothing)),
        MouseButton::Right => Some((2, TitleClick::Menu)),
        _ => None,
    }
}

/// The names are those of GNOME's settings.
pub(crate) fn set_title_click(button: MouseButton, action: &str) {
    let Some((at, _)) = click_place(button) else { return };
    let action = match action {
        "toggle-maximize" => TitleClick::Maximize,
        "minimize" => TitleClick::Minimize,
        "menu" => TitleClick::Menu,
        _ => TitleClick::Nothing,
    };
    CLICKS.lock().unwrap_or_else(PoisonError::into_inner)[at] = Some(action);
}

/// Which buttons a title bar has on both sides, once the desktop has said so.
pub fn button_layout() -> Option<WindowButtonLayout> {
    BUTTONS.get()
}

/// Takes a window off the screen or brings it back. False if it isn't an ordinary window on Wayland.
pub fn set_window_hidden(window: RawWindowHandle, is_hidden: bool) -> bool {
    find(window).is_some_and(|window| window.set_hidden(is_hidden))
}

/// Closes it as the desktop's own button does, which the program can answer with something else.
/// False if it isn't an ordinary window on Wayland.
pub fn close_window(window: RawWindowHandle) -> bool {
    find(window).is_some_and(|window| window.ask_to_close())
}

/// None if it isn't a window on Wayland.
pub fn is_window_hidden(window: RawWindowHandle) -> Option<bool> {
    find(window).map(|window| window.is_hidden())
}

pub(crate) fn set_button_layout(layout: WindowButtonLayout) {
    BUTTONS.set(Some(layout));
}

pub(crate) fn add(window: &WaylandWindowStatePtr) {
    WINDOWS.with_borrow_mut(|windows| windows.push(window.clone()));
}

pub(crate) fn remove(window: &WaylandWindowStatePtr) {
    let removed = WINDOWS.with_borrow_mut(|windows| {
        let at = windows.iter().position(|known| known.ptr_eq(window))?;
        Some(windows.swap_remove(at))
    });
    drop(removed);
}

fn find(window: RawWindowHandle) -> Option<WaylandWindowStatePtr> {
    let RawWindowHandle::Wayland(handle) = window else { return None };
    let surface = handle.surface.as_ptr();
    WINDOWS.with_borrow(|windows| windows.iter().find(|window| window.is_surface(surface)).cloned())
}
