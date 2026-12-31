#[cfg(not(any(windows, target_os = "linux", target_os = "macos", target_os = "ios", target_os = "android")))]
mod absent;
#[cfg(target_os = "android")]
mod android;
#[cfg(any(target_os = "macos", target_os = "ios"))]
mod apple;
mod ears;
#[cfg(target_os = "ios")]
mod ios;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
mod media;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
mod no_phone;
#[cfg(target_os = "android")]
mod phone;
#[cfg(any(target_os = "linux", target_os = "android"))]
mod pictures;
#[cfg(windows)]
mod windows;
#[cfg(any(windows, target_os = "linux", target_os = "android"))]
mod worker;

#[cfg(not(any(windows, target_os = "linux", target_os = "macos", target_os = "ios", target_os = "android")))]
pub use absent::Controls;
#[cfg(any(target_os = "macos", target_os = "ios"))]
pub use apple::Controls;
pub use ears::{Ears, Heard, Watched};
#[cfg(target_os = "ios")]
pub use ios::Phone;
pub use media::{Buttons, Media, Picture, Press};
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub use no_phone::Phone;
#[cfg(target_os = "android")]
pub use phone::Phone;
#[cfg(any(windows, target_os = "linux", target_os = "android"))]
pub use worker::Controls;
