use std::fs::{File, read_dir};
use std::io::{Error, Result};
use std::path::Path;
use std::process::Command;

use ferristube_update::Version;

use super::tools::{CODESIGN, PLUTIL, read, run};
use crate::copy::marker;

// As the packager writes them into `Info.plist`.
const IDENTIFIER: &str = "dev.deftu.FerrisTube";
const PROGRAM: &str = "ferristube";

// Whether `app` is a whole FerrisTube of this version.
pub fn check(app: &Path, version: &Version) -> Result<()> {
    let version = version.to_string();
    for (key, wanted) in
        [("CFBundleIdentifier", IDENTIFIER), ("CFBundleExecutable", PROGRAM), ("CFBundleShortVersionString", &version)]
    {
        let found = info(app, key)?;
        if found != wanted {
            return Err(Error::other(format!("{key} is {found} instead of {wanted}")));
        }
    }
    // Without it, the new version would never look for updates again.
    if marker(&app.join("Contents/Resources")).as_deref() != Some("dmg") {
        return Err(Error::other("it isn't one of our packages"));
    }
    // It has nobody's name in it. It only says that no file is missing, changed or too many.
    run(Command::new(CODESIGN).args(["--verify", "--deep", "--strict"]).arg(app))
}

fn info(app: &Path, key: &str) -> Result<String> {
    read(Command::new(PLUTIL).args(["-extract", key, "raw", "-o", "-"]).arg(app.join("Contents/Info.plist")))
}

// Nothing in it may lead out of it. An app has links of its own, such as those between the versions of a library.
pub fn check_links(app: &Path) -> Result<()> {
    let app = app.canonicalize()?;
    each(&app, &mut |path| {
        let kind = path.symlink_metadata()?.file_type();
        let belongs = if kind.is_symlink() {
            path.read_link()?.is_relative() && path.canonicalize().is_ok_and(|target| target.starts_with(&app))
        } else {
            kind.is_file() || kind.is_dir()
        };
        if belongs { Ok(()) } else { Err(Error::other(format!("{} doesn't belong into an app", path.display()))) }
    })
}

pub fn size(app: &Path) -> u64 {
    let mut size = 0;
    let result = each(app, &mut |path| {
        size += path.symlink_metadata()?.len();
        Ok(())
    });
    if let Err(error) = result {
        log::warn!("measuring {}: {error}", app.display());
    }
    size
}

// Otherwise a power cut after the swap can leave empty files.
pub fn write_through(app: &Path) -> Result<()> {
    each(app, &mut |path| if path.symlink_metadata()?.is_file() { File::open(path)?.sync_all() } else { Ok(()) })
}

// Never follows a link.
fn each(folder: &Path, act: &mut impl FnMut(&Path) -> Result<()>) -> Result<()> {
    for entry in read_dir(folder)? {
        let entry = entry?;
        act(&entry.path())?;
        if entry.file_type()?.is_dir() {
            each(&entry.path(), act)?;
        }
    }
    Ok(())
}
