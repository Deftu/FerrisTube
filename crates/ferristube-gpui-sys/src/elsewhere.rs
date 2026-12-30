mod absent;
mod moving;
mod power;
mod sphere;
#[cfg(not(target_os = "macos"))]
mod unshaped;
mod video;

pub use absent::{Curtain, LastFrame, display_on_screen, place_on_screen, set_shortcut_icons};
#[cfg(target_os = "linux")]
pub use absent::{shows_hdr, watch_display};
pub use moving::MovesWindow;
pub use power::BatteryWatch;
#[cfg(not(target_os = "macos"))]
pub use unshaped::{OldShape, change_shape, has_own_shape, narrow_window, reshape_window, standing, widen_window};
pub use video::{changes, frame, paint_filtered_video, paint_video, request_present};
