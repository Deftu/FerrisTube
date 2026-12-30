mod input;
mod keeper;
mod manifest;
mod numbered;
mod playlist;
mod segment;
mod source;
mod timeline;

use std::ops::Range;
use std::pin::Pin;
use std::sync::Arc;

use anyhow::Result;

use crate::fetch::Location;

pub use input::SegmentInput;
pub use keeper::{CATCH_UP_SPEED, keep};
pub use manifest::{Manifest, ManifestAudio, ManifestVideo};
pub use source::SegmentSource;
pub use timeline::Timeline;

// Asks YouTube for the stream again, because its address expired or to see whether it's still live.
pub type Renew = Arc<dyn Fn() -> Pin<Box<dyn Future<Output = Result<Renewed>> + Send>> + Send + Sync>;

pub struct Renewed {
    // Nothing if YouTube no longer has this stream.
    pub address: Option<LiveAddress>,
    pub is_live: bool,
}

#[derive(Clone)]
pub enum LiveAddress {
    // YouTube's own way: `sq=5` on the end of the address gives segment 5.
    Numbered(Location),
    // An HLS media playlist.
    Playlist(Location),
}

#[derive(Clone)]
pub struct LiveTrack {
    pub address: LiveAddress,
    pub renew: Renew,
}

pub struct LiveTracks {
    pub video: LiveTrack,
    pub audio: LiveTrack,
    pub timing: LiveTiming,
    // Nothing is the live edge.
    pub start: Option<f64>,
}

#[derive(Clone, Debug)]
pub struct LiveTiming {
    // How long a segment is, in seconds.
    pub segment: f64,
    // How far back it goes. 0 means that there is no going back.
    pub window: f64,
    // How many segments to stay behind the live edge.
    pub readahead: u32,
    pub is_low_latency: bool,
    // The stream has ended, but YouTube hasn't turned it into a normal video yet.
    pub is_over: bool,
}

#[derive(Clone, Debug)]
pub struct LiveStatus {
    // The newest moment of the stream.
    pub edge: f64,
    pub behind: f64,
    pub seekable: Range<f64>,
    pub is_at_edge: bool,
    pub is_catching_up: bool,
    pub can_seek: bool,
    pub is_over: bool,
}
