mod downloads;
mod facing;
mod files;
mod haptics;
mod home_icon;
mod log_privacy;
mod logging;
mod paths;
mod photos;

use std::fs::{create_dir_all, read_dir, read_to_string};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow};
use gpui::{App, Application, AssetSource};
pub use gpui_platform_ios::keep_gestures;
use gpui_platform_ios::{Way, current_platform, hold_orientation};
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_foundation::{
    NSBundle, NSFileManager, NSLocale, NSNumber, NSSearchPathDirectory, NSSearchPathDomainMask, NSString, NSURL,
    NSURLIsExcludedFromBackupKey,
};
use objc2_ui_kit::UIDevice;

use crate::{Folders, Turn};

pub use self::downloads::{
    ask_for_notifications, download_presses, forget_downloaded, show_downloads, tell_downloaded,
};
pub use self::facing::{feel, knows_facing};
pub use self::files::{pick_file, save_file};
pub use self::haptics::haptic;
pub use self::home_icon::{change_home_icon, changes_icon, home_icon};
pub use self::paths::{is_on_mobile_data, local_networks, networks};
pub use self::photos::{save_picture, save_to_gallery, tidy_gallery};

const LICENCES: &str = "licenses";
// In `Info.plist`, from the packager.
const PUBLISHED: &str = "FerrisTubePublished";

// Only comes back when iOS ends the app.
pub fn launch(assets: impl AssetSource, start: fn(Folders, &mut App) -> Result<()>) {
    logging::start();
    // iOS passes on what the app was opened with right after the start, and only to those who listen by then.
    downloads::hear_presses();
    let app = Application::with_platform(current_platform(false)).with_assets(assets);
    app.on_open_urls(|links| links.into_iter().for_each(files::open));
    app.run(move |cx| {
        if let Err(error) = Folders::find().and_then(|folders| start(folders.with_log(), cx)) {
            log::error!("starting: {error:#}");
        }
    });
}

pub fn turn(turn: Turn) {
    hold_orientation(match turn {
        Turn::Free => None,
        Turn::Sideways => Some(Way::Sideways),
        Turn::Upright => Some(Way::Upright),
    });
}

impl Folders {
    fn find() -> Result<Self> {
        let files = system_folder(NSSearchPathDirectory::ApplicationSupportDirectory)?.join("FerrisTube");
        create_dir_all(&files).context("making the app's folder")?;
        // Downloads can be many gigabytes, and secrets stay on this phone anyway.
        if let Err(error) = keep_out_of_backups(&files) {
            log::warn!("{error:#}");
        }
        Ok(Self { files, cache: system_folder(NSSearchPathDirectory::CachesDirectory)? })
    }
}

// iOS puts the one that was chosen for this app in front.
pub fn languages() -> Vec<String> {
    NSLocale::preferredLanguages().iter().map(|tag| tag.to_string()).collect()
}

fn system_folder(directory: NSSearchPathDirectory) -> Result<PathBuf> {
    let found = NSFileManager::defaultManager()
        .URLsForDirectory_inDomains(directory, NSSearchPathDomainMask::UserDomainMask)
        .firstObject();
    let path = found.and_then(|folder| folder.path()).context("iOS didn't name the app's folders")?;
    Ok(path.to_string().into())
}

fn keep_out_of_backups(folder: &Path) -> Result<()> {
    let folder = file_address(folder)?;
    // SAFETY: iOS documents a number for this key, which is a constant of the framework.
    unsafe { folder.setResourceValue_forKey_error(Some(&NSNumber::new_bool(true)), NSURLIsExcludedFromBackupKey) }
        .map_err(|error| anyhow!("keeping the app's folder out of backups: {}", error.localizedDescription()))
}

fn file_address(path: &Path) -> Result<Retained<NSURL>> {
    let path = path.to_str().context("the file's path isn't text")?;
    Ok(NSURL::fileURLWithPath(&NSString::from_str(path)))
}

// Since iOS 16, only "iPhone" or "iPad", unless Apple allows an app the name that the person gave it.
pub fn device_name() -> String {
    MainThreadMarker::new().map_or_else(|| "iPhone".into(), |main| UIDevice::currentDevice(main).name().to_string())
}

// The signature can't tell, as everybody signs the app again to install it.
pub fn is_published() -> bool {
    let mark = NSBundle::mainBundle().objectForInfoDictionaryKey(&NSString::from_str(PUBLISHED));
    mark.and_then(|mark| mark.downcast::<NSString>().ok()).is_some_and(|mark| mark.to_string() == "yes")
}

fn licence_folder() -> Result<PathBuf> {
    let resources = NSBundle::mainBundle().resourcePath().context("the app has no folder for its files")?;
    Ok(PathBuf::from(resources.to_string()).join(LICENCES))
}

pub fn licences() -> Vec<String> {
    let names = || -> Result<Vec<String>> {
        let entries = read_dir(licence_folder()?)?;
        let mut names: Vec<_> =
            entries.map(|entry| Ok(entry?.file_name().to_string_lossy().into_owned())).collect::<Result<_>>()?;
        names.sort_unstable();
        Ok(names)
    };
    names().unwrap_or_else(|error| {
        log::warn!("the licences: {error:#}");
        Vec::new()
    })
}

pub fn licence(name: &str) -> Result<String> {
    read_to_string(licence_folder()?.join(name)).with_context(|| format!("reading the licence {name}"))
}
