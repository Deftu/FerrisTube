use std::fs;
use std::path::Path;

use anyhow::{Result, ensure};
use jiff::Timestamp;
use serde::Serialize;
use serde::de::DeserializeOwned;

const MAX_SIZE: u64 = 8 << 20;
const DAY: i64 = 24 * 60 * 60;

pub fn now() -> i64 {
    Timestamp::now().as_second()
}

// Whether what was asked at `time` still counts. A clock that was set back doesn't make it last longer.
pub fn is_fresh(time: i64) -> bool {
    (0..DAY).contains(&(now() - time))
}

pub fn read<T: DeserializeOwned + Default>(path: &Path) -> Result<T> {
    if !path.is_file() {
        return Ok(T::default());
    }
    ensure!(fs::metadata(path)?.len() <= MAX_SIZE, "{} is too long", path.display());
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}

pub fn write(path: &Path, value: &impl Serialize) -> Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let partial = path.with_extension("partial");
    fs::write(&partial, serde_json::to_vec(value)?)?;
    Ok(fs::rename(partial, path)?)
}
