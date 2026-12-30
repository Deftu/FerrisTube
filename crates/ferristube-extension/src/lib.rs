pub mod capitals;
mod info;
mod options;
mod video;

use std::ops::Range;

use anyhow::Result;
use futures::FutureExt;
use futures::future::BoxFuture;

pub use info::{Choice, Entries, Info, Kind, OptionInfo};
pub use options::{Added, Entry, MAX_ENTRY_LENGTH, Options, Value};
pub use video::{Branding, Dislikes, Rating, Segment, SegmentAction, VideoExtras};

// Everything an extension can add. The app never calls one that is switched off.
pub trait Extension: Send + Sync {
    fn info(&self) -> &'static Info;

    // Whether it's worth asking for a video, or for one in a list.
    fn has_video(&self) -> bool {
        true
    }

    fn has_branding(&self) -> bool {
        true
    }

    // Whether the other options leave this one anything to do.
    fn is_available(&self, _option: &str, _options: &Options) -> bool {
        true
    }

    // Words that aren't on the page, but that someone may look for an option with.
    fn search_words(&self, _option: &str) -> &'static str {
        ""
    }

    // For the video that is about to play. `length` is in seconds, and only known once it has loaded.
    fn video<'a>(
        &'a self,
        _video_id: &'a str,
        _length: Option<f64>,
        _options: &'a Options,
    ) -> BoxFuture<'a, Result<VideoExtras>> {
        async { Ok(VideoExtras::default()) }.boxed()
    }

    // Whether `video` knows how many dislikes there are.
    fn has_dislikes(&self) -> bool {
        false
    }

    // For one that was saved with a download. Nothing if it's not wanted any more.
    fn saved_segment(&self, _id: &str, _name: &str, _range: Range<f64>, _options: &Options) -> Option<Segment> {
        None
    }

    // For a rating of your own that YouTube has saved.
    fn rate<'a>(&'a self, _video_id: &'a str, _rating: Rating, _options: &'a Options) -> BoxFuture<'a, Result<()>> {
        async { Ok(()) }.boxed()
    }

    // YouTube's own title, tidied up. Nothing keeps it. This is called while drawing.
    fn title(&self, _original: &str, _options: &Options) -> Option<String> {
        None
    }

    // For a video in a list. Nothing keeps YouTube's own.
    fn branding<'a>(&'a self, _video_id: &'a str, _options: &'a Options) -> BoxFuture<'a, Result<Option<Branding>>> {
        async { Ok(None) }.boxed()
    }
}
