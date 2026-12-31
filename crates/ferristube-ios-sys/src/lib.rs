#![cfg(target_os = "ios")]

mod events;
mod screen;

pub use events::{Topic, happened, listen};
pub use screen::{on_main, present, root_controller, top_controller, window_scene};
