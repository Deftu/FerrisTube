use std::fs::File;
use std::io::{Read, Seek};
use std::path::Path;

use sha2::{Digest, Sha256};

use crate::problem::{Problem, ProblemKind};

const PART: usize = 1 << 16;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Package {
    // A plain name, never a path.
    pub file: String,
    pub size: u64,
    pub sha256: [u8; 32],
}

impl Package {
    // Reads all of it. Go on with this file and not with the path, behind which there may be another file by then.
    pub fn open(&self, path: &Path) -> Result<File, Problem> {
        let mut file = File::open(path).map_err(Problem::disk)?;
        let size = file.metadata().map_err(Problem::disk)?.len();
        if size != self.size {
            return Err(Problem::not_genuine(format!("{} has {size} bytes instead of {}", self.file, self.size)));
        }
        let mut hash = Sha256::new();
        let mut part = vec![0; PART];
        loop {
            match file.read(&mut part).map_err(Problem::disk)? {
                0 => break,
                length => hash.update(&part[..length]),
            }
        }
        self.compare(hash)?;
        file.rewind().map_err(Problem::disk)?;
        Ok(file)
    }

    pub(crate) fn compare(&self, hash: Sha256) -> Result<(), Problem> {
        let hash = hash.finalize();
        if hash[..] == self.sha256 {
            Ok(())
        } else {
            Err(Problem::new(ProblemKind::NotGenuine, format!("{} has the wrong hash: {hash:x}", self.file)))
        }
    }
}
