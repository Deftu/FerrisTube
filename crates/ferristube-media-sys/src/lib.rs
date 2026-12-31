#[cfg(not(any(windows, target_os = "linux", target_os = "macos", target_os = "android")))]
mod absent;
#[cfg(target_os = "android")]
mod android;
mod ears;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
mod media;
#[cfg(not(target_os = "android"))]
mod no_phone;
#[cfg(target_os = "android")]
mod phone;
#[cfg(any(target_os = "linux", target_os = "android"))]
mod pictures;
#[cfg(windows)]
mod windows;
#[cfg(any(windows, target_os = "linux", target_os = "android"))]
mod worker;

#[cfg(not(any(windows, target_os = "linux", target_os = "macos", target_os = "android")))]
pub use absent::Controls;
pub use ears::{Ears, Heard, Watched};
#[cfg(target_os = "macos")]
pub use macos::Controls;
pub use media::{Buttons, Media, Picture, Press};
#[cfg(not(target_os = "android"))]
pub use no_phone::Phone;
#[cfg(target_os = "android")]
pub use phone::Phone;
#[cfg(any(windows, target_os = "linux", target_os = "android"))]
pub use worker::Controls;
