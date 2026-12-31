#[cfg(not(target_os = "ios"))]
use anyhow::Result;

#[cfg(target_os = "ios")]
pub use crate::ios::share;

// Whether the system has a menu with the apps that can take a link or a text.
pub const CAN_SHARE: bool = cfg!(any(target_os = "android", target_os = "ios"));

#[cfg(target_os = "android")]
pub fn share(title: Option<&str>, text: &str) -> Result<()> {
    use ferristube_android_sys::Argument::{MaybeText, Text};

    ferristube_android_sys::call_static("Links", "share", &[MaybeText(title), Text(text)])
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn share(_: Option<&str>, _: &str) -> Result<()> {
    anyhow::bail!("there is no such menu here")
}
