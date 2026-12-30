use std::cell::RefCell;

use anyhow::{Context, Result};
use gpui::Window;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{ClientMessageEvent, ConnectionExt, EventMask, UNMAP_NOTIFY_EVENT, UnmapNotifyEvent};
use x11rb::rust_connection::RustConnection;

const REMOVE: u32 = 0;
const ADD: u32 = 1;
// A normal program asks for it, and not a pager.
const SOURCE: u32 = 1;

thread_local! {
    static HIDDEN: RefCell<Vec<u32>> = const { RefCell::new(Vec::new()) };
}

pub fn raw(window: &Window) -> Option<RawWindowHandle> {
    Some(HasWindowHandle::window_handle(window).ok()?.as_raw())
}

pub fn id(window: &Window) -> Option<u32> {
    match raw(window)? {
        RawWindowHandle::Xcb(handle) => Some(handle.window.get()),
        RawWindowHandle::Xlib(handle) => u32::try_from(handle.window).ok(),
        _ => None,
    }
}

// The server and the window manager take these from any connection.
struct Desktop {
    connection: RustConnection,
    root: u32,
}

impl Desktop {
    fn reach() -> Result<Self> {
        let (connection, screen) = x11rb::connect(None).context("reaching the X server")?;
        let root = connection.setup().roots.get(screen).context("no screen")?.root;
        Ok(Self { connection, root })
    }

    fn atom(&self, name: &str) -> Result<u32> {
        Ok(self.connection.intern_atom(false, name.as_bytes())?.reply()?.atom)
    }
}

pub fn keep_above(window: u32, is_above: bool) -> Result<()> {
    let desktop = Desktop::reach()?;
    let (state, above) = (desktop.atom("_NET_WM_STATE")?, desktop.atom("_NET_WM_STATE_ABOVE")?);
    let action = if is_above { ADD } else { REMOVE };
    let message = ClientMessageEvent::new(32, window, state, [action, above, 0, SOURCE, 0]);
    let mask = EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY;
    desktop.connection.send_event(false, desktop.root, mask, message)?.check()?;
    Ok(())
}

// Reaches the window as if its manager's own button had been pressed.
pub fn ask_to_close(window: u32) -> Result<()> {
    let desktop = Desktop::reach()?;
    let (protocols, delete) = (desktop.atom("WM_PROTOCOLS")?, desktop.atom("WM_DELETE_WINDOW")?);
    let message = ClientMessageEvent::new(32, window, protocols, [delete, 0, 0, 0, 0]);
    desktop.connection.send_event(false, window, EventMask::NO_EVENT, message)?.check()?;
    Ok(())
}

pub fn is_hidden(window: u32) -> bool {
    HIDDEN.with_borrow(|hidden| hidden.contains(&window))
}

pub fn set_hidden(window: u32, is_wanted: bool) -> Result<()> {
    if is_hidden(window) == is_wanted {
        return Ok(());
    }
    let desktop = Desktop::reach()?;
    if is_wanted {
        desktop.connection.unmap_window(window)?.check()?;
        // Also tells a manager that has taken the window off the screen itself, when it was minimized.
        let event = UnmapNotifyEvent {
            response_type: UNMAP_NOTIFY_EVENT,
            sequence: 0,
            event: desktop.root,
            window,
            from_configure: false,
        };
        let mask = EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY;
        desktop.connection.send_event(false, desktop.root, mask, event)?.check()?;
        HIDDEN.with_borrow_mut(|hidden| hidden.push(window));
    } else {
        desktop.connection.map_window(window)?.check()?;
        HIDDEN.with_borrow_mut(|hidden| hidden.retain(|&known| known != window));
    }
    Ok(())
}
