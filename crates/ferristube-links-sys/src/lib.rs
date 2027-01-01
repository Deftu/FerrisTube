#[cfg(target_os = "android")]
mod android;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
mod engine;
#[cfg(target_os = "ios")]
mod ios;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
mod program;
mod share;
// Linux takes links in a way of its own, and leaves some of the functions there unused.
#[cfg(not(any(windows, target_os = "android", target_os = "ios")))]
#[cfg_attr(target_os = "linux", allow(dead_code))]
mod unix;
#[cfg(windows)]
mod windows;

use futures::channel::mpsc::UnboundedReceiver;
use serde::{Deserialize, Serialize};

#[cfg(target_os = "android")]
pub use android::{Claim, Registry, claim, link_argument};
#[cfg(target_os = "ios")]
pub use ios::{Claim, Registry, claim, link_argument};
#[cfg(target_os = "linux")]
pub use linux::{Registry, link_argument};
pub use program::{Engine, Program, Programs};
pub use share::{CAN_SHARE, share};
#[cfg(not(any(windows, target_os = "android", target_os = "ios")))]
pub use unix::{Claim, claim, others_run};
#[cfg(target_os = "macos")]
pub use unix::{Registry, link_argument};
#[cfg(windows)]
pub use windows::{Claim, Registry, claim, link_argument, others_run};

pub const SCHEME: &str = "ferristube";
// Everything after it on the command line is the link.
pub const LINK_FLAG: &str = "--link";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Browser {
    pub id: String,
    pub name: String,
    launch: Launch,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum Launch {
    Command(String),
    // From the Microsoft Store, which has no program to start directly.
    App(String),
}

pub enum Start {
    // What later starts of the program pass on.
    First(UnboundedReceiver<String>, Claim),
    PassedOn,
}
