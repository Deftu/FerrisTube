#[cfg(target_os = "linux")]
mod access;
mod begin;
mod copy;
mod edition;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(not(windows))]
mod plan;
mod update;
#[cfg(not(windows))]
mod watch;
#[cfg(windows)]
mod windows;
#[cfg(not(windows))]
mod work;

pub use begin::{Begin, Note, Sign, begin};
pub use copy::Copy;
pub use update::{Finish, Update, Waiting};
