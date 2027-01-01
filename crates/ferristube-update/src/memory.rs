use std::fs::{File, create_dir_all, read, rename};
use std::io::{ErrorKind, Write};
use std::path::Path;

use anyhow::{Context, Result};
use jiff::Timestamp;
use semver::Version;
use serde::{Deserialize, Serialize};
use serde_json::{from_slice, to_vec};

// What has to outlive the app. None of it is trusted: at worst, a card shows once too often or not at all.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Memory {
    pub checked: Option<Timestamp>,
    // The version that the person was last told about.
    pub shown: Option<Version>,
    // A version that didn't start and was replaced with the one before.
    pub taken_back: Option<Version>,
    // The server asked for a break until then.
    pub paused_until: Option<Timestamp>,
}

impl Memory {
    pub fn load(path: &Path) -> Self {
        let bytes = match read(path) {
            Ok(bytes) => bytes,
            Err(error) => {
                if error.kind() != ErrorKind::NotFound {
                    log::warn!("reading what's known about updates: {error}");
                }
                return Self::default();
            }
        };
        from_slice(&bytes).unwrap_or_else(|error| {
            log::warn!("reading what's known about updates: {error}");
            Self::default()
        })
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        let save = || -> Result<()> {
            if let Some(folder) = path.parent() {
                create_dir_all(folder)?;
            }
            let new = path.with_extension("new");
            let mut file = File::create(&new)?;
            file.write_all(&to_vec(self)?)?;
            file.sync_all()?;
            Ok(rename(&new, path)?)
        };
        save().context("saving what's known about updates")
    }
}
