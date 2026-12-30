mod language;
mod listener;
mod microphone;
mod model;
mod recognizer;
mod speech;

use anyhow::Error;

pub use language::{LANGUAGES, Language};
pub use listener::Listener;
pub use microphone::PERMISSION_PAGE;
pub use model::{MODEL, Model};
pub use recognizer::is_supported;

// Samples in a second, which is the only rate that the model knows.
const RATE: usize = 16_000;

#[derive(Debug)]
pub enum Heard {
    // The microphone is open.
    Listening,
    // What it sounds like so far. Later words can change earlier ones.
    Words(String),
    // The microphone is closed, but the last words are still being worked out.
    Ended,
    // Nothing comes after this one or the next.
    Done(String),
    Failed(Problem),
}

#[derive(Debug)]
pub enum Problem {
    NothingHeard,
    NoMicrophone,
    // The system keeps programs away from the microphone.
    NoPermission,
    Other(Error),
}
