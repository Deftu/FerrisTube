use std::fs::{self, File, create_dir_all, rename};
use std::io::Write;
use std::path::Path;

use anyhow::{Result, ensure};
use serde::Serialize;
use serde::de::DeserializeOwned;

const MAX_SIZE: u64 = 8 << 20;

// Leaves the old file as it is until the new one is whole. Two at once would write into each other.
pub fn replace_file(path: &Path, text: &[u8]) -> Result<()> {
    if let Some(folder) = path.parent() {
        create_dir_all(folder)?;
    }
    let partial = path.with_extension("partial");
    let mut file = File::create(&partial)?;
    file.write_all(text)?;
    // Otherwise a power cut can leave an empty file under the right name.
    file.sync_all()?;
    drop(file);
    rename(partial, path)?;
    Ok(())
}

// Nothing yet if there is no such file.
pub fn read_file<T: DeserializeOwned + Default>(path: &Path) -> Result<T> {
    if !path.is_file() {
        return Ok(T::default());
    }
    ensure!(fs::metadata(path)?.len() <= MAX_SIZE, "{} is too long", path.display());
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}

pub fn write_file(path: &Path, value: &impl Serialize) -> Result<()> {
    replace_file(path, &serde_json::to_vec(value)?)
}
