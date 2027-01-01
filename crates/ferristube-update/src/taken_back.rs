use std::fs::{File, create_dir_all, read, remove_file, rename};
use std::io::{Error, ErrorKind, Result, Write};
use std::path::Path;

use semver::Version;
use serde::{Deserialize, Serialize};
use serde_json::{from_slice, to_vec};

use crate::install::Why;

// A version whose install failed. This one is back. Kept in a file until the person has heard of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TakenBack {
    pub version: Version,
    // Nothing if nobody knows.
    pub why: Option<Why>,
}

impl TakenBack {
    // Nothing if that version runs by now.
    pub fn read(path: &Path, running: &Version) -> Option<Self> {
        let kept = match read(path) {
            Ok(bytes) => from_slice::<Self>(&bytes).map_err(Error::other),
            Err(error) if error.kind() == ErrorKind::NotFound => return None,
            Err(error) => Err(error),
        };
        let kept = kept.inspect_err(|error| log::warn!("reading which update failed: {error}")).ok();
        let kept = kept.filter(|kept| kept.version.cmp_precedence(running).is_gt());
        if kept.is_none() {
            Self::forget(path);
        }
        kept
    }

    pub fn keep(&self, path: &Path) -> Result<()> {
        // Somebody who never changed a setting has no folder for them yet.
        if let Some(folder) = path.parent() {
            create_dir_all(folder)?;
        }
        let new = path.with_extension("new");
        let mut file = File::create(&new)?;
        file.write_all(&to_vec(self)?)?;
        file.sync_all()?;
        rename(new, path)
    }

    pub fn forget(path: &Path) {
        if let Err(error) = remove_file(path)
            && error.kind() != ErrorKind::NotFound
        {
            log::warn!("forgetting which update failed: {error}");
        }
    }
}
