#[cfg(target_os = "android")]
mod android;
#[cfg(not(windows))]
mod elsewhere;
#[cfg(windows)]
mod windows;

#[cfg(not(windows))]
pub use elsewhere::{Microphone, PERMISSION_PAGE};
#[cfg(windows)]
pub use windows::{Microphone, PERMISSION_PAGE};
