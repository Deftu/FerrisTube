use raw_window_handle::HasWindowHandle;

use crate::Desk;

// Only Windows has a setup.
pub fn desk() -> Desk {
    Desk::default()
}

pub fn set_window_shown(_: &impl HasWindowHandle, _: bool) {}
