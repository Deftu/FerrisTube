#[cfg(target_os = "android")]
mod android;

use std::path::PathBuf;

#[cfg(target_os = "android")]
pub use android::{device_name, is_on_mobile_data, launch, licence, licences, turn};
#[cfg(target_os = "android")]
#[doc(hidden)]
pub use gpui_platform_android::android_main;

// What only this app can read.
#[derive(Clone, Debug)]
pub struct Folders {
    pub files: PathBuf,
    // The system empties this one when it needs room.
    pub cache: PathBuf,
}

// Which way round the app shows, whatever way the phone is held.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Turn {
    // As the phone and its settings say.
    Free,
    // Both last until the person holds the phone that way.
    Sideways,
    Upright,
}

// What the person calls it.
#[cfg(not(target_os = "android"))]
pub fn device_name() -> String {
    "Phone".into()
}

// Whether each byte may cost the person something.
#[cfg(not(target_os = "android"))]
pub fn is_on_mobile_data() -> bool {
    false
}

// What the app's package has about other people's work. Slow enough for a thread of its own, as `licence` is.
#[cfg(not(target_os = "android"))]
pub fn licences() -> Vec<String> {
    vec!["LICENSE".into(), "THIRD-PARTY.md".into()]
}

#[cfg(not(target_os = "android"))]
pub fn licence(name: &str) -> anyhow::Result<String> {
    Ok(match name {
        "LICENSE" => include_str!("../../../LICENSE").into(),
        _ => include_str!("../../../THIRD-PARTY.md").into(),
    })
}

// There's nothing to turn on a computer.
#[cfg(not(target_os = "android"))]
pub fn turn(_: Turn) {}

// Makes a library an app that a phone can start: its assets, and the function that opens its window. On a computer, it
// stays a library.
#[cfg(target_os = "android")]
#[macro_export]
macro_rules! phone_app {
    ($assets:expr, $start:path) => {
        fn main() -> ::gpui::ApplicationHandle {
            $crate::launch($assets, $start)
        }

        $crate::android_main!(main);
    };
}

#[cfg(not(target_os = "android"))]
#[macro_export]
macro_rules! phone_app {
    ($assets:expr, $start:path) => {
        const _: fn() = || {
            let _ = $assets;
        };
        const _: fn($crate::Folders, &mut ::gpui::App) -> ::anyhow::Result<()> = $start;
    };
}
