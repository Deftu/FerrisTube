mod place;
mod swap;
mod unpack;

use std::env::{current_exe, var_os};
use std::ffi::{CStr, OsStr};
use std::path::Path;

use ferristube_update::{Package, Problem, Version};

pub use self::place::Place;
pub use self::swap::Ready;
use crate::copy::Copy;
use crate::update::{Finish, Waiting};
use crate::watch::PATIENCE;

// Flatpak puts it into every program's file system. Only Flatpak itself can replace the program there.
const FLATPAK: &str = "/.flatpak-info";

pub fn find() -> Option<Copy> {
    let place = if Path::new(FLATPAK).exists() { Place::Fixed } else { here(Place::find)? };
    Some(Copy {
        kind: place.kind(),
        system: c_library(),
        room_to_install: place.room_to_install(),
        by_hand: None,
        place,
    })
}

fn here(find: fn(&Path, Option<&OsStr>, Option<&OsStr>) -> Option<Place>) -> Option<Place> {
    let program = current_exe().ok()?;
    find(&program, var_os("APPIMAGE").as_deref(), var_os("APPDIR").as_deref())
}

// The version that the programs of a package need, or a newer one.
fn c_library() -> String {
    // SAFETY: it returns a text that lives as long as the program.
    let version = unsafe { CStr::from_ptr(libc::gnu_get_libc_version()) };
    version.to_string_lossy().into_owned()
}

pub fn prepare(place: &Place, package: &Package, file: &Path, version: &Version) -> Result<Ready, Problem> {
    Ready::prepare(place, package, file, version)
}

pub fn keep(ready: Ready) {
    ready.keep();
}

pub fn waiting(_: &Path, settings: &Path, running: &Version) -> Waiting<Ready> {
    // An update is never prepared in the other places.
    here(Place::locate).map_or(Waiting::Nothing, |place| Ready::waiting(&place, settings, running))
}

pub fn finish(ready: Ready, finish: Finish<'_>) {
    ready.finish(finish, PATIENCE);
}
