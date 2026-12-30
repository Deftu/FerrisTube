use std::path::Path;

#[cfg(target_os = "android")]
use anyhow::Context;
use anyhow::Result;
#[cfg(target_os = "android")]
use ferristube_android_sys::Argument::{Bool, Text};
#[cfg(target_os = "android")]
use ferristube_android_sys::{call_static, call_static_text};

// Copies a file into the phone's own folder for videos or for music, where other apps find it. Returns the name it got
// there. Takes a while.
#[cfg(target_os = "android")]
pub fn save_to_gallery(file: &Path, name: &str, is_video: bool) -> Result<String> {
    let path = file.to_str().context("the file's path isn't text")?;
    let saved = call_static_text("Gallery", "save", &[Text(path), Text(name), Bool(is_video)])?;
    Ok(saved.unwrap_or_else(|| name.to_owned()))
}

// Removes what an earlier copy left there, if the app was ended in the middle of it.
#[cfg(target_os = "android")]
pub fn tidy_gallery() -> Result<()> {
    call_static("Gallery", "tidy", &[])
}

#[cfg(not(target_os = "android"))]
pub fn save_to_gallery(_: &Path, name: &str, _: bool) -> Result<String> {
    Ok(name.to_owned())
}

#[cfg(not(target_os = "android"))]
pub fn tidy_gallery() -> Result<()> {
    Ok(())
}
