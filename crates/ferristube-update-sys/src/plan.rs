use std::fs::{File, read, rename};
use std::io::{Error, ErrorKind, Result, Write};
use std::path::{Component, Path, PathBuf};

use ferristube_update::{TakenBack, Version, Why};
use serde::{Deserialize, Serialize};
use serde_json::{from_slice, to_vec};

const FILE: &str = "plan.json";

// Written down before each step, so that the next start can undo what a power cut left half done.
#[derive(Debug, Serialize, Deserialize)]
pub struct Plan {
    pub version: String,
    pub stage: Stage,
    // In the order in which they're replaced.
    pub items: Vec<Item>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    Ready,
    // For the next start.
    Kept,
    // Some files may be new and some old.
    Moving,
    // The new version is in place.
    Moved,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Item {
    // Below the folder of the program. A file, or a folder that has nobody else's files.
    pub path: PathBuf,
    pub was_there: bool,
}

impl Plan {
    pub fn read(work: &Path) -> Option<Self> {
        let plan = match read(work.join(FILE)) {
            Ok(bytes) => from_slice::<Self>(&bytes).map_err(Error::other).and_then(|plan| {
                let is_plain = plan.items.iter().all(|item| is_plain(&item.path));
                if is_plain { Ok(plan) } else { Err(Error::other("it leads out of the folder")) }
            }),
            Err(error) if error.kind() == ErrorKind::NotFound => return None,
            Err(error) => Err(error),
        };
        plan.inspect_err(|error| log::warn!("reading the plan of an update: {error}")).ok()
    }

    pub fn enter(&mut self, stage: Stage, work: &Path) -> Result<()> {
        self.stage = stage;
        let new = work.join("plan.new");
        let mut file = File::create(&new)?;
        file.write_all(&to_vec(self)?)?;
        file.sync_all()?;
        rename(new, work.join(FILE))
    }

    // For the person, if it couldn't even begin.
    pub fn failed(&self) -> Option<TakenBack> {
        Some(TakenBack { version: Version::parse(&self.version).ok()?, why: Some(Why::NotReplaced) })
    }

    pub fn is_newer_than(&self, running: &Version) -> bool {
        Version::parse(&self.version).is_ok_and(|version| version.cmp_precedence(running).is_gt())
    }
}

// Below the folder that it's joined to, whatever that is.
fn is_plain(path: &Path) -> bool {
    path.components().next().is_some() && path.components().all(|part| matches!(part, Component::Normal(_)))
}
