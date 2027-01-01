use std::path::PathBuf;

use anyhow::{Context, Result};
use ferristube_android_sys::Argument::{Bytes, Int, Text};
use ferristube_android_sys::{call_static, call_static_bool, call_static_text, prepare};
use gpui::{App, Application, ApplicationHandle, AssetSource};
use gpui_platform_android::current_platform;

use crate::home_icon::repair_home_icon;
use crate::{Folders, Haptic, Turn};

pub fn launch(assets: impl AssetSource, start: fn(Folders, &mut App) -> Result<()>) -> ApplicationHandle {
    // Java passes on the link that the app was opened with right after this function.
    if let Err(error) = prepare() {
        log::error!("reaching Java: {error:#}");
    }
    repair_home_icon();
    let platform = current_platform().expect("Android starts apps on the main thread");
    Application::with_platform(platform).with_assets(assets).run_embedded(move |cx| {
        if let Err(error) = Folders::find().and_then(|folders| start(folders, cx)) {
            log::error!("starting: {error:#}");
        }
    })
}

pub fn turn(turn: Turn) {
    let way = match turn {
        Turn::Free => 0,
        Turn::Sideways => 1,
        Turn::Upright => 2,
    };
    if let Err(error) = call_static("Turning", "turn", &[Int(way)]) {
        log::warn!("the phone wasn't turned: {error:#}");
    }
}

pub fn haptic(haptic: Haptic) {
    let kind = match haptic {
        Haptic::Tick => 0,
        Haptic::LongPress => 1,
        Haptic::Confirm => 2,
        Haptic::Reject => 3,
    };
    if let Err(error) = call_static("Haptics", "play", &[Int(kind)]) {
        log::warn!("the phone didn't vibrate: {error:#}");
    }
}

pub fn say_cannot_draw() {
    if let Err(error) = call_static("Phone", "sayCannotDraw", &[]) {
        log::warn!("nobody was told that the app can't draw: {error:#}");
    }
}

// From Android 13 on, the system shows what was copied, and tells screen readers.
pub fn shows_copies() -> bool {
    call_static_bool("Phone", "showsCopies", &[]).unwrap_or_else(|error| {
        log::warn!("Android's version: {error:#}");
        false
    })
}

pub fn announce(text: &str) {
    if let Err(error) = call_static("Phone", "announce", &[Text(text)]) {
        log::warn!("the screen reader wasn't told: {error:#}");
    }
}

pub fn languages() -> Vec<String> {
    let tags = call_static_text("Phone", "languages", &[]).unwrap_or_else(|error| {
        log::warn!("the phone's languages: {error:#}");
        None
    });
    tags.unwrap_or_default().split(',').filter(|tag| !tag.is_empty()).map(str::to_owned).collect()
}

// Whether each byte may cost the person something.
pub fn is_on_mobile_data() -> bool {
    call_static_bool("Phone", "isOnMobileData", &[]).unwrap_or_else(|error| {
        log::warn!("the phone's network: {error:#}");
        false
    })
}

pub fn licences() -> Vec<String> {
    let names = call_static_text("Phone", "licences", &[]).unwrap_or_else(|error| {
        log::warn!("the licences: {error:#}");
        None
    });
    names.unwrap_or_default().lines().map(str::to_owned).collect()
}

pub fn licence(name: &str) -> Result<String> {
    call_static_text("Phone", "licence", &[Text(name)])?.context("the licence is empty")
}

// Where the phone's gallery finds it.
pub fn save_picture(name: &str, png: &[u8]) -> Result<()> {
    call_static("Pictures", "save", &[Text(name), Bytes(png)])
}

// What the person calls it.
pub fn device_name() -> String {
    let name = call_static_text("Phone", "deviceName", &[]).unwrap_or_else(|error| {
        log::warn!("the phone's name: {error:#}");
        None
    });
    name.unwrap_or_else(|| "Phone".into())
}

impl Folders {
    fn find() -> Result<Self> {
        let folder = |method| -> Result<PathBuf> {
            let path = call_static_text("Phone", method, &[])?;
            Ok(path.context("Android didn't name the app's folders")?.into())
        };
        Ok(Self { files: folder("filesFolder")?, cache: folder("cacheFolder")? })
    }
}
