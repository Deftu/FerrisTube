use std::path::PathBuf;
use std::sync::Arc;

use jiff::Timestamp;

use crate::choice::Choice;
use crate::info::SharedInfo;
use crate::problem::Problem;
use crate::video_id::VideoId;

#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    // False until the folder has been read.
    pub is_loaded: bool,
    // In the order they download.
    pub items: Vec<Arc<Item>>,
    pub damaged: Arc<[Damaged]>,
    // Why the downloads folder can't be used.
    pub problem: Option<Problem>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub id: VideoId,
    // Empty until YouTube has answered, if the request had none.
    pub title: String,
    pub channel: String,
    pub info: SharedInfo,
    pub duration: f64,
    pub choice: Choice,
    // Reads like "1080p60". Nothing for sound only, and until YouTube has answered.
    pub quality: Option<String>,
    pub added: Timestamp,
    pub thumbnail: Option<PathBuf>,
    // On disk, in bytes, with the pictures and so on.
    pub saved: u64,
    // Nothing until YouTube has answered.
    pub size: Option<u64>,
    // Extras that didn't load, in words for the person.
    pub missing: Vec<String>,
    pub state: State,
}

#[derive(Clone, Debug, PartialEq)]
pub enum State {
    Waiting,
    // Bytes per second. 0 while it asks YouTube, waits for the ads' time or has no connection.
    Downloading { speed: u64 },
    // By the person, or because of the problem.
    Paused(Option<Problem>),
    Failed(Problem),
    Finished(Timestamp),
}

// The other downloads are fine. Downloading the video again replaces it.
#[derive(Clone, Debug)]
pub struct Damaged {
    pub id: VideoId,
    pub folder: PathBuf,
    pub problem: Problem,
}
