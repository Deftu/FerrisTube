mod association;
mod com;
mod command;
mod only_one;
mod registry;
mod startup;

use std::fs::canonicalize;
use std::path::Path;

pub use command::link_argument;
pub use only_one::{Claim, claim, others_run};
pub use registry::Registry;

fn is_same(path: &Path, other: &Path) -> bool {
    path == other || canonicalize(path).is_ok_and(|path| canonicalize(other).is_ok_and(|other| path == other))
}
