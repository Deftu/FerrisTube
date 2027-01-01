use std::path::PathBuf;
use std::sync::Arc;

use reqwest::ClientBuilder;
use semver::Version;
use serde::{Deserialize, Serialize};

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
    // What the person has to do themselves.
    pub by_hand: Option<ByHand>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Why {
    // It crashed at its start, or couldn't be started at all.
    DidntStart,
    // The setup refused, gave no answer or was blocked. Nothing has changed.
    NoSetup,
    // Its files couldn't take the place of the old ones.
    NotReplaced,
    // A newer setup gave a reason that this version doesn't know.
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ByHand {
    // Move the app to the applications. Until then, `kind` is nothing.
    MoveFirst,
    // Get the new version from its page. `kind` is nothing.
    Download,
    // The program ends and shows the new version, which they drag over this one. Nothing waits for the next start then.
    // `was_refused`: the system has just stopped the program from doing it.
    Drag { was_refused: bool },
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
