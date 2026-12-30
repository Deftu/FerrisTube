mod absent;
mod moving;
mod power;
mod sphere;
mod video;

pub use absent::{Curtain, LastFrame, display_on_screen, place_on_screen, set_shortcut_icons};
#[cfg(target_os = "linux")]
pub use absent::{shows_hdr, watch_display};
pub use moving::MovesWindow;
pub use power::BatteryWatch;
pub use video::{changes, frame, paint_filtered_video, paint_video, request_present};
