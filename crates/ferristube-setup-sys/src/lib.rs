mod desk;
#[cfg(not(windows))]
mod elsewhere;
mod talk;
#[cfg(windows)]
mod windows;

pub use desk::{Contrast, Desk};
#[cfg(not(windows))]
pub use elsewhere::{desk, set_window_shown};
pub use talk::{Chapter, End, Engine, Job, Left, Opening, Problem, Stuck, Told, Videos, Why};
#[cfg(windows)]
pub use windows::{desk, set_window_shown};
