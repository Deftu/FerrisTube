use std::ffi::OsStr;
#[cfg(not(target_os = "macos"))]
use std::fs::remove_dir;
use std::fs::{DirBuilder, File, OpenOptions, TryLockError, read, rename, symlink_metadata};
use std::io::{Error, ErrorKind, Result, Write};
#[cfg(unix)]
use std::os::unix::fs::{DirBuilderExt, MetadataExt};
use std::path::Path;
#[cfg(not(target_os = "macos"))]
use std::process::id;

pub const KEPT_FREE: u64 = 200 << 20;
pub const SETTINGS: &str = "settings.json";
const LOCK: &str = "in-use.lock";

// The folder where an update is made ready. Only one program works in it at a time.
pub fn lock(work: &Path) -> Result<File> {
    make(work)?;
    let file = OpenOptions::new().write(true).create(true).truncate(false).open(work.join(LOCK))?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(TryLockError::WouldBlock) => Err(ErrorKind::ResourceBusy.into()),
        // Some network drives have no locks.
        Err(TryLockError::Error(error)) => {
            log::warn!("locking an update: {error}");
            Ok(file)
        }
    }
}

// Also as a link that leads nowhere.
pub fn is_there(work: &Path) -> bool {
    symlink_metadata(work).is_ok()
}

// What lies in it is started, moved and deleted later on. So nobody else may have made it, or write into it.
fn make(work: &Path) -> Result<()> {
    let mut folder = DirBuilder::new();
    #[cfg(unix)]
    folder.mode(0o700);
    match folder.create(work) {
        Err(error) if error.kind() != ErrorKind::AlreadyExists => return Err(error),
        _ => {}
    }
    if is_ours_alone(work)? {
        Ok(())
    } else {
        let message = format!("{} isn't a folder that only this person can change", work.display());
        Err(Error::new(ErrorKind::PermissionDenied, message))
    }
}

#[cfg(unix)]
fn is_ours_alone(work: &Path) -> Result<bool> {
    let folder = symlink_metadata(work)?;
    // SAFETY: it has no conditions.
    let me = unsafe { libc::geteuid() };
    Ok(folder.is_dir() && folder.uid() == me && folder.mode() & 0o022 == 0)
}

#[cfg(not(unix))]
fn is_ours_alone(work: &Path) -> Result<bool> {
    Ok(symlink_metadata(work)?.is_dir())
}

// Some drives don't keep who a folder belongs to, or let everybody write.
#[cfg(not(target_os = "macos"))]
pub fn can_make(folder: &Path) -> bool {
    let trial = folder.join(format!(".ferristube-{}.update", id()));
    let is_made = make(&trial).is_ok();
    ignore_missing(remove_dir(&trial), &trial);
    is_made
}

// A power cut right afterwards must not leave half of it, as the other one is deleted or changed then. Without the rights
// of the file, as one that can't be written couldn't be replaced later.
fn copy_through(from: &Path, to: &Path) -> Result<()> {
    let bytes = read(from)?;
    let mut file = File::create(to)?;
    file.write_all(&bytes)?;
    file.sync_all()
}

// The new version can change them in a way that the old one doesn't understand.
pub fn keep_settings(settings: &Path, work: &Path) -> Result<()> {
    // Under its name it's whole, as it replaces the real one later.
    let partial = work.join("settings.partial");
    match copy_through(settings, &partial) {
        Ok(()) => rename(partial, work.join(SETTINGS)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

pub fn put_settings_back(settings: &Path, work: &Path) -> Result<()> {
    let kept = work.join(SETTINGS);
    // On the same drive, it takes no room, which there may not be.
    if !kept.exists() || rename(&kept, settings).is_ok() {
        return Ok(());
    }
    let partial = settings.with_extension("partial");
    copy_through(&kept, &partial)?;
    rename(partial, settings)
}

pub fn ignore_missing(result: Result<()>, name: impl AsRef<OsStr>) {
    if let Err(error) = result
        && error.kind() != ErrorKind::NotFound
    {
        log::warn!("deleting {:?} of an update: {error}", name.as_ref());
    }
}
