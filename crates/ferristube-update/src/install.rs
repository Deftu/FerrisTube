use std::path::PathBuf;
use std::sync::Arc;

use reqwest::ClientBuilder;
use semver::Version;

use crate::kind::Kind;
use crate::package::Package;
use crate::problem::Problem;
use crate::source::Source;

// What this copy of the app is. Nobody looks for updates for a copy that has none.
pub struct Edition {
    pub source: Source,
    // From `client_builder`.
    pub client: ClientBuilder,
    pub running: Version,
    // Nothing if this copy can't replace itself.
    pub kind: Option<Kind>,
    // The version of the system, numbers with dots.
    pub system: String,
    // In bytes, besides the package itself.
    pub room_to_install: u64,
    pub installer: Arc<dyn Installer>,
    // The version that the last install was about, if it failed and this one is back.
    pub taken_back: Option<Version>,
}

// Puts a package in the place of the running app.
pub trait Installer: Send + Sync {
    // Everything that can fail without harm, such as checking the package once more. May block for long, and is never
    // called on the thread of a window.
    fn prepare(&self, order: &Order) -> Result<Box<dyn Prepared>, Problem>;
}

// One of the two has to be called, and neither blocks.
pub trait Prepared: Send {
    // The program ends right after this, and the new version starts. Without a window if this one's is hidden.
    fn finish_at_exit(self: Box<Self>, is_hidden: bool);

    // The next start puts it in.
    fn keep(self: Box<Self>);
}

pub struct Order {
    pub version: Version,
    pub package: Package,
    pub path: PathBuf,
}
