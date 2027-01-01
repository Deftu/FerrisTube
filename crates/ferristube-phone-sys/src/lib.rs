#[cfg(target_os = "android")]
mod android;
mod downloads;
mod facing;
mod files;
mod gallery;
mod home_icon;
#[cfg(target_os = "ios")]
mod ios;
mod local_network;
mod network;
mod updates;

use std::path::PathBuf;

#[cfg(target_os = "android")]
pub use android::{
    announce, device_name, haptic, is_on_mobile_data, is_published, languages, launch, licence, licences, save_picture,
    say_cannot_draw, shows_copies, turn,
};
pub use downloads::{
    DownloadNotice, DownloadPress, ask_for_notifications, download_presses, forget_downloaded, show_downloads,
    tell_downloaded,
};
pub use facing::{Facing, Facings, knows_facing};
pub use files::{pick_file, save_file};
pub use gallery::{PLACE_OF_SOUNDS, PLACE_OF_VIDEOS, save_to_gallery, tidy_gallery};
#[cfg(target_os = "android")]
#[doc(hidden)]
pub use gpui_platform_android::android_main;
#[cfg(target_os = "android")]
pub use gpui_platform_android::keep_gestures;
pub use home_icon::{HomeIcon, change_home_icon, changes_icon, home_icon};
#[cfg(target_os = "ios")]
pub use ios::{
    device_name, haptic, is_on_mobile_data, is_published, keep_gestures, languages, launch, licence, licences,
    save_picture, turn,
};
pub use local_network::{Hearing, local_networks};
pub use network::{Network, networks};
pub use updates::{
    InstallStep, Refusal, SelfUpdate, ask_to_install_updates, install_update, may_install_updates, self_update,
};

// Whether an app may make machine code while it runs.
pub const MAY_COMPILE: bool = !cfg!(target_os = "ios");
// Whether apps such as AltStore put new versions in, as the app can't do it itself.
pub const HAS_STORES: bool = cfg!(target_os = "ios");

// What only this app can read.
#[derive(Clone, Debug)]
pub struct Folders {
    pub files: PathBuf,
    // The system empties this one when it needs room.
    pub cache: PathBuf,
}

impl Folders {
    pub fn logs(&self) -> PathBuf {
        self.files.join("logs")
    }

    #[cfg(any(target_os = "android", target_os = "ios"))]
    fn with_log(self) -> Self {
        ferristube_log::open(self.logs(), env!("CARGO_PKG_VERSION"));
        self
    }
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

// What the phone lets a finger feel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Haptic {
    // One step of something that has several.
    Tick,
    LongPress,
    Confirm,
    Reject,
}

// A computer has nothing to feel.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn haptic(_: Haptic) {}

// Nothing of the app can say it if it gets no window to draw into.
#[cfg(not(target_os = "android"))]
pub fn say_cannot_draw() {}

// Whether the system itself says that something was copied.
#[cfg(not(target_os = "android"))]
pub fn shows_copies() -> bool {
    false
}

// For a screen reader, about something that no button or place on the screen says.
#[cfg(not(target_os = "android"))]
pub fn announce(_: &str) {}

// What the person calls it.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn device_name() -> String {
    "Phone".into()
}

// What the person speaks, the most wanted first, like "de-AT". What they chose for this app alone comes before the rest.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn languages() -> Vec<String> {
    Vec::new()
}

// Whether each byte may cost the person something.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn is_on_mobile_data() -> bool {
    false
}

// Nobody publishes the phone app for computers.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn is_published() -> bool {
    false
}

// What the app's package has about other people's work. Slow enough for a thread of its own, as `licence` is.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn licences() -> Vec<String> {
    vec!["LICENSE".into(), "THIRD-PARTY.md".into()]
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn licence(name: &str) -> anyhow::Result<String> {
    Ok(match name {
        "LICENSE" => include_str!("../../../LICENSE").into(),
        _ => include_str!("../../../THIRD-PARTY.md").into(),
    })
}

// A PNG, among the phone's own pictures. It waits for the disk.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn save_picture(_: &str, _: &[u8]) -> anyhow::Result<()> {
    anyhow::bail!("a computer has no gallery")
}

// A swipe that begins in this area of the window is never the system's way back. Left, top, right and bottom, in pixels.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn keep_gestures(_: Option<[i32; 4]>) {}

// There's nothing to turn on a computer.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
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

// The app's executable only has to call this, on the main thread.
#[cfg(target_os = "ios")]
#[macro_export]
macro_rules! phone_app {
    ($assets:expr, $start:path) => {
        #[unsafe(no_mangle)]
        pub extern "C" fn ferristube_main() {
            $crate::launch($assets, $start);
        }
    };
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
#[macro_export]
macro_rules! phone_app {
    ($assets:expr, $start:path) => {
        const _: fn() = || {
            let _ = $assets;
        };
        const _: fn($crate::Folders, &mut ::gpui::App) -> ::anyhow::Result<()> = $start;
    };
}
