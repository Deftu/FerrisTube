use std::fs;
use std::path::{Path, PathBuf};

use anyhow::Result;

use crate::Picture;

// The system reads the picture from a file, and keeps it under its name. There is one at a time.
pub struct Pictures {
    folder: PathBuf,
    count: u32,
    kept: Option<PathBuf>,
}

impl Pictures {
    pub fn new(folder: PathBuf) -> Self {
        Self { folder, count: 0, kept: None }
    }

    // Nothing if there is none, or if it can't be saved.
    pub fn keep(&mut self, picture: Option<&Picture>) -> Option<&Path> {
        self.clear();
        let picture = picture?;
        let kind = match picture {
            Picture::Jpeg(_) => "jpg",
            Picture::Png(_) => "png",
        };
        self.count += 1;
        let path = self.folder.join(format!("{}.{kind}", self.count));
        match write(&self.folder, &path, picture.file()) {
            Ok(()) => self.kept = Some(path),
            Err(error) => log::warn!("the media controls have no picture: {error:#}"),
        }
        self.kept.as_deref()
    }

    // Also what is left of an earlier start.
    pub fn clear(&mut self) {
        self.kept = None;
        for entry in fs::read_dir(&self.folder).into_iter().flatten().flatten() {
            if let Err(error) = fs::remove_file(entry.path()) {
                log::debug!("an old picture stays: {error}");
            }
        }
    }
}

impl Drop for Pictures {
    fn drop(&mut self) {
        self.clear();
    }
}

fn write(folder: &Path, path: &Path, file: &[u8]) -> Result<()> {
    fs::create_dir_all(folder)?;
    Ok(fs::write(path, file)?)
}
