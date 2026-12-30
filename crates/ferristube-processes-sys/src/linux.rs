use std::fs::{read_dir, read_to_string};

use anyhow::{Context, Result};

pub const IS_SUPPORTED: bool = true;

// Linux cuts them off here.
const LONGEST_NAME: usize = 15;

pub fn is_running(names: &[&str]) -> Result<bool> {
    let is_wanted =
        |running: &str| names.iter().any(|name| name.get(..LONGEST_NAME).unwrap_or(name).eq_ignore_ascii_case(running));
    for process in read_dir("/proc").context("listing the programs")?.flatten() {
        let is_process = process.file_name().to_string_lossy().starts_with(|letter: char| letter.is_ascii_digit());
        // One that has just ended has no name any more.
        if is_process && read_to_string(process.path().join("comm")).is_ok_and(|name| is_wanted(name.trim_end())) {
            return Ok(true);
        }
    }
    Ok(false)
}
