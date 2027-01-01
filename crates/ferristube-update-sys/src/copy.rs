use std::fs::read_to_string;
use std::path::Path;

use ferristube_update::{ByHand, Kind, Package, Problem, Version};

#[cfg(target_os = "linux")]
use crate::linux as system;
#[cfg(target_os = "macos")]
use crate::macos as system;
use crate::update::Update;
#[cfg(windows)]
use crate::windows as system;

// The packager puts it beside the program. Whoever packages the program for others leaves it out, and is then the one
// who brings updates.
const MARKER: &str = "package";

// The running copy of the program.
pub struct Copy {
    // Nothing if it can't replace itself. Then people can only be told that there's a new version.
    pub kind: Option<Kind>,
    // As `Setup::system`.
    pub system: String,
    // Roughly what installing needs besides the package.
    pub room_to_install: u64,
    // What the person has to do, where this copy can't do it.
    pub by_hand: Option<ByHand>,
    pub(crate) place: system::Place,
}

impl Copy {
    // Nothing if it isn't from one of our packages, so it must never look for updates. Reads from the disk.
    pub fn find() -> Option<Self> {
        system::find()
    }

    // Checks the package once more and gets everything ready beside the program, which goes on running. Takes seconds.
    pub fn prepare(&self, package: &Package, file: &Path, version: &Version) -> Result<Update, Problem> {
        system::prepare(&self.place, package, file, version).map(Update::new)
    }
}

pub(crate) fn marker(folder: &Path) -> Option<String> {
    Some(read_to_string(folder.join(MARKER)).ok()?.trim().to_owned())
}
