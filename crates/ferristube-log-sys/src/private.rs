use std::fs::{File, OpenOptions, create_dir_all};
use std::io::Result;
use std::path::Path;

// On Linux and a Mac, other people on the same computer can often read what is in a home folder.
pub fn private_folder(folder: &Path) -> Result<()> {
    create_dir_all(folder)?;
    only_owner(folder, 0o700);
    Ok(())
}

// To write at its end.
pub fn open_private(path: &Path) -> Result<File> {
    let mut options = OpenOptions::new();
    options.append(true).create(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let file = options.open(path)?;
    keep_private(path);
    Ok(file)
}

// For one that is there already.
pub fn keep_private(path: &Path) {
    only_owner(path, 0o600);
}

// A stick may not know any rights, and a log is worth more than none.
#[cfg(unix)]
fn only_owner(path: &Path, rights: u32) {
    use std::fs::{Permissions, set_permissions};
    use std::os::unix::fs::PermissionsExt;
    let _ = set_permissions(path, Permissions::from_mode(rights));
}

// Windows and phones already keep them to the person.
#[cfg(not(unix))]
fn only_owner(_: &Path, _: u32) {}
