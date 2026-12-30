use std::fs::{create_dir_all, rename, write};
use std::io;
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::Duration;

use anyhow::{Context, Result};

// Another program can be reading the file just then.
const TRIES: usize = 5;
const PAUSE: Duration = Duration::from_millis(40);

// Holds the title of what plays, or nothing. It's never there by half.
#[derive(Clone, Debug)]
pub struct TitleFile(PathBuf);

impl TitleFile {
    pub fn new(path: PathBuf) -> Self {
        Self(path)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    // Blocks.
    pub fn write(&self, title: &str) -> Result<()> {
        if let Some(folder) = self.0.parent() {
            create_dir_all(folder)?;
        }
        let partial = self.0.with_extension("partial");
        write(&partial, one_line(title)).context("writing the title for other programs")?;
        let mut tries = 1;
        loop {
            match rename(&partial, &self.0) {
                Err(error) if tries < TRIES && error.kind() == io::ErrorKind::PermissionDenied => {
                    tries += 1;
                    sleep(PAUSE);
                }
                renamed => return renamed.context("replacing the title for other programs"),
            }
        }
    }
}

fn one_line(title: &str) -> String {
    title.split_whitespace().collect::<Vec<_>>().join(" ")
}
