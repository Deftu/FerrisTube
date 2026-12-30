use std::fs::{create_dir_all, read_to_string, remove_file, write};
use std::path::Path;

use anyhow::{Context, Result};

#[cfg(target_os = "linux")]
use crate::linux::entry;
#[cfg(target_os = "macos")]
use crate::macos::entry;

pub fn add(file: &Path, program: &Path, argument: &str) -> Result<()> {
    let entry = entry(program, argument)?;
    if read_to_string(file).is_ok_and(|known| known == entry) {
        return Ok(());
    }
    create_dir_all(file.parent().context("the file has no folder")?)?;
    Ok(write(file, entry)?)
}

pub fn remove(file: &Path, program: &Path, argument: &str) -> Result<()> {
    let entry = entry(program, argument)?;
    if read_to_string(file).is_ok_and(|known| known == entry) {
        remove_file(file)?;
    }
    Ok(())
}
