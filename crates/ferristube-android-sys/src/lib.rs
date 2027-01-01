// What the other `sys` crates need to reach Java. The classes in `java` have to be compiled into the app.
#![cfg(target_os = "android")]

mod events;
mod java;
mod tls;

use anyhow::{Context, Result};

pub use events::{Event, Topic, listen};
pub use java::{
    Argument, call_static, call_static_bool, call_static_bytes, call_static_ints, call_static_long, call_static_text,
    class, with_env,
};
pub use jni;

// Goes first in the app's main function: before any connection, and before Java passes on the link that the app was
// opened with.
pub fn prepare() -> Result<()> {
    events::register().context("listening to Java")?;
    tls::prepare().context("setting up the check of certificates")
}
