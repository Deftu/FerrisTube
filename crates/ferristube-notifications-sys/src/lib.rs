#[cfg(target_os = "android")]
mod android;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
mod news;
mod pace;
#[cfg(windows)]
mod windows;

use std::path::PathBuf;

#[cfg(target_os = "android")]
pub use android::Center;
#[cfg(target_os = "linux")]
pub use linux::Center;
#[cfg(target_os = "macos")]
pub use macos::Center;
pub use news::{Item, New, News};
pub use pace::{Failure, Pace};
#[cfg(windows)]
pub use windows::Center;

// How the system names the app that notifications come from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sender {
    pub name: String,
    // A PNG file.
    pub icon: PathBuf,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Notification {
    // Comes back when it's clicked.
    pub id: String,
    pub title: String,
    pub text: Option<String>,
    // Shown as a circle.
    pub avatar: Option<PathBuf>,
    pub picture: Option<PathBuf>,
    pub is_silent: bool,
}
