mod crash;
mod last_end;
#[cfg(not(target_os = "android"))]
mod line;
mod machine;
mod package;

pub use crash::{catch_crashes, let_go, place_of, write_now};
pub use last_end::{LastEnd, last_end};
pub use machine::machine;
pub use package::package;

// What a log says at the start of a line once the app has crashed.
pub const CRASHED: &str = "== crashed: ";
