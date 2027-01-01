mod crash;
mod debugger;
mod last_end;
#[cfg(not(target_os = "android"))]
mod line;
mod machine;
mod package;
mod private;

pub use crash::{catch_crashes, let_go, main_thread_frames, place_of, remember_main_thread, write_now};
pub use debugger::is_debugged;
pub use last_end::{LastEnd, last_end};
pub use machine::machine;
pub use package::package;
pub use private::{keep_private, open_private, private_folder};

// What a log says at the start of a line once the app has crashed.
pub const CRASHED: &str = "== crashed: ";
