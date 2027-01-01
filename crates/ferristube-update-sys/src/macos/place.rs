use std::env::home_dir;
use std::ffi::{CString, OsString};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use super::bundle::size;
use crate::copy::marker;

const APPLICATIONS: &str = "/Applications";

#[derive(Clone, Debug, PartialEq)]
pub enum Place {
    // An app that may be replaced, by its folder that ends in `.app`.
    App(PathBuf),
    // Among the applications, but somebody else has to allow changes.
    Fixed(PathBuf),
    // On the disk image, in the folder for downloads, or in the hidden one where macOS starts an app that nobody has
    // moved yet.
    Elsewhere,
}

impl Place {
    // Nothing if the program isn't from one of our disk images.
    pub fn find(program: &Path) -> Option<Self> {
        let program = program.canonicalize().ok()?;
        let contents = program.parent()?.parent()?;
        if marker(&contents.join("Resources"))? != "dmg" {
            return None;
        }
        let app = contents.parent()?;
        let folder = app.parent()?;
        let own = home_dir().map(|home| home.join("Applications"));
        let is_among = |applications: &Path| {
            applications.canonicalize().is_ok_and(|applications| folder.starts_with(applications))
        };
        if !is_among(Path::new(APPLICATIONS)) && !own.is_some_and(|own| is_among(&own)) {
            return Some(Self::Elsewhere);
        }
        let app = app.to_owned();
        Some(if may_change(folder) && may_change(&app) { Self::App(app) } else { Self::Fixed(app) })
    }

    // The new version is about as large as this one.
    pub fn room_to_install(&self) -> u64 {
        match self {
            Self::App(app) => size(app),
            _ => 0,
        }
    }
}

// Beside the app, so that both are on the same drive. Hidden, or people would see two of them.
pub fn work(app: &Path) -> PathBuf {
    let mut name = OsString::from(".");
    name.push(app.file_stem().unwrap_or_default());
    name.push(".update");
    app.with_file_name(name)
}

// Only asks. Trying it out could make macOS warn people about an app that changes apps.
fn may_change(path: &Path) -> bool {
    let Ok(path) = CString::new(path.as_os_str().as_bytes()) else { return false };
    // SAFETY: the path is a text with an end, and outlives the call.
    unsafe { libc::access(path.as_ptr(), libc::W_OK) == 0 }
}
