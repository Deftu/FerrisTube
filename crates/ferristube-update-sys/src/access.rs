use std::fs::{OpenOptions, remove_file};
use std::path::{Path, PathBuf};
use std::process;

// The only sure way to know is to try.
pub(crate) fn can_write(folder: &Path) -> bool {
    let file: PathBuf = folder.join(format!(".ferristube-{}", process::id()));
    let is_written = OpenOptions::new().write(true).create_new(true).open(&file).is_ok();
    if is_written && let Err(error) = remove_file(&file) {
        log::warn!("deleting {}: {error}", file.display());
    }
    is_written
}
