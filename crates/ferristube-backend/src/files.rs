use std::fs::{File, create_dir_all, rename};
use std::io::Write;
use std::path::Path;

use anyhow::Result;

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
