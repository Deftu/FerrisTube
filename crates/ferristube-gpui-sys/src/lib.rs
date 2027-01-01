#![cfg_attr(
    target_os = "android",
    allow(clippy::missing_const_for_thread_local, reason = "it misreads Android's version of the macro")
)]

#[cfg(target_os = "android")]
mod android;
// Linux and phones have their own for some of what is in there.
#[cfg(not(windows))]
#[cfg_attr(any(target_os = "linux", target_os = "android", target_os = "ios"), allow(dead_code, unused_imports))]
mod elsewhere;
#[cfg(not(target_os = "macos"))]
mod end;
mod filter;
mod glow;
mod graphics;
#[cfg(target_os = "ios")]
mod ios;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
mod shape;
#[cfg(any(windows, target_os = "macos"))]
mod sizing;
mod system;
#[cfg(not(target_os = "android"))]
mod unblurred;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "android")]
pub use android::*;
#[cfg(target_os = "ios")]
pub use ios::*;
#[cfg(target_os = "linux")]
pub use linux::*;
#[cfg(target_os = "macos")]
pub use macos::*;
#[cfg(windows)]
pub use windows::*;

#[cfg(not(any(windows, target_os = "linux", target_os = "macos", target_os = "ios", target_os = "android")))]
compile_error!("video and the titlebar aren't supported on this platform yet");

use std::sync::Arc;

use ferristube_video_sys::{Colors, Sphere, Texture, View};

#[cfg(not(target_os = "macos"))]
pub use end::run_until_end;
pub use filter::Filter;
pub use glow::Glow;
pub use graphics::graphics;
pub use shape::{Shape, Side, Standing, Widths};
pub use system::{ProgramIcon, System};
#[cfg(not(target_os = "android"))]
pub use unblurred::blur_below;

#[derive(Clone)]
pub struct Picture {
    pub texture: Arc<Texture>,
    pub colors: Colors,
    // Nothing for an ordinary video.
    pub sphere: Option<Seen>,
}

// What shows of a video that goes all around the person. It fills the whole place that it's painted into.
#[derive(Clone)]
pub struct Seen {
    pub sphere: Arc<Sphere>,
    pub view: View,
}

// On the taskbar, in percent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Progress {
    None,
    Unknown,
    Running(u8),
    Paused(u8),
    Failed(u8),
}

pub trait PictureSource: Send + Sync + 'static {
    fn picture(&self, adapter: i64) -> Option<Picture>;
}
