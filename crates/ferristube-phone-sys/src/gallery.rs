#[cfg(not(target_os = "ios"))]
use std::path::Path;

#[cfg(target_os = "android")]
use anyhow::Context;
#[cfg(not(target_os = "ios"))]
use anyhow::Result;
#[cfg(target_os = "android")]
use ferristube_android_sys::Argument::{Bool, Text};
#[cfg(target_os = "android")]
use ferristube_android_sys::{call_static, call_static_text};

#[cfg(target_os = "ios")]
pub use crate::ios::{save_to_gallery, tidy_gallery};

// Where saved videos and sounds go, as the person knows it. An iPhone only takes some videos among its photos, and only
// says so when it gets them.
pub const PLACE_OF_VIDEOS: &str = if cfg!(target_os = "ios") { "Photos or Files" } else { "Movies" };
pub const PLACE_OF_SOUNDS: &str = if cfg!(target_os = "ios") { "Files" } else { "Music" };

// Copies a file to where other apps find it, and returns the place. Takes a while.
#[cfg(target_os = "android")]
pub fn save_to_gallery(file: &Path, name: &str, is_video: bool) -> Result<&'static str> {
    let path = file.to_str().context("the file's path isn't text")?;
    call_static_text("Gallery", "save", &[Text(path), Text(name), Bool(is_video)])?;
    Ok(if is_video { PLACE_OF_VIDEOS } else { PLACE_OF_SOUNDS })
}

// Removes what an earlier copy left there, if the app was ended in the middle of it.
#[cfg(target_os = "android")]
pub fn tidy_gallery() -> Result<()> {
    call_static("Gallery", "tidy", &[])
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn save_to_gallery(_: &Path, _: &str, is_video: bool) -> Result<&'static str> {
    Ok(if is_video { PLACE_OF_VIDEOS } else { PLACE_OF_SOUNDS })
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn tidy_gallery() -> Result<()> {
    Ok(())
}
