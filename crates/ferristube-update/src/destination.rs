use std::io::Write;
use std::path::PathBuf;

use crate::package::Package;
use crate::problem::Problem;

// Where a package is loaded to. Everything here may block, and is never called on the window's thread.
pub trait Destination: Send + Sync {
    // If it's already there. Has to be sure that it's the right one.
    fn find(&self, package: &Package) -> Option<Loaded>;

    fn begin(&self, package: &Package) -> Result<Box<dyn Incoming>, Problem>;

    // Nothing is newer than the running version, so what was loaded is of no use.
    fn clear(&self);
}

// Dropping it without `finish` throws away what was written.
pub trait Incoming: Write + Send {
    // Only called once size and hash are right.
    fn finish(self: Box<Self>) -> Result<Loaded, Problem>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Loaded {
    File(PathBuf),
    // Android's installer already has it, under this number.
    Session(i32),
}
