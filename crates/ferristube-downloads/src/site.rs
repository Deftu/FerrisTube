use std::sync::Arc;

use anyhow::Result;
use ferristube_innertube::{Cue, SphereFormat};
use ferristube_player::Location;
use futures::future::BoxFuture;
use serde::{Deserialize, Serialize};

use crate::choice::Offer;
use crate::comments::SavedComment;
use crate::info::{Info, SavedSegment};
use crate::video_id::VideoId;

// Where videos come from. A refusal fails with `ferristube_innertube::Refused`.
pub trait Site: Send + Sync + 'static {
    // `has_agreed` is whether the person has read what YouTube warns of before this video, and said yes.
    fn video(&self, id: VideoId, has_agreed: bool) -> BoxFuture<'_, Result<Arc<dyn SiteVideo>>>;
}

pub trait SiteVideo: Send + Sync {
    // Its sizes can be missing. `SiteStream::size` has them.
    fn offer(&self) -> &Offer;
    fn stream<'a>(&'a self, track: &'a Track) -> BoxFuture<'a, Result<SiteStream>>;
    fn details(&self) -> BoxFuture<'_, Result<Details>>;
    // `token` comes from `Details::comments`.
    fn comments<'a>(&'a self, token: &'a str) -> BoxFuture<'a, Result<Vec<SavedComment>>>;
    // The largest there is, as a JPEG or PNG file.
    fn thumbnail(&self) -> BoxFuture<'_, Result<Vec<u8>>>;
    // Nothing if there is none at this address any more.
    fn picture<'a>(&'a self, address: &'a str) -> BoxFuture<'a, Result<Option<Vec<u8>>>>;
    fn captions<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<Vec<Cue>>>;
}

#[derive(Clone, Debug, PartialEq)]
pub enum Track {
    // A `VideoOffer::label`.
    Video(String),
    // An `AudioOffer::track`.
    Audio(Option<String>),
}

#[derive(Clone, Debug)]
pub struct SiteStream {
    pub location: Location,
    pub id: StreamId,
    pub size: Option<u64>,
    pub container: Container,
    // Set if the picture goes all around the person.
    pub sphere: Option<SphereFormat>,
}

// Bytes of two streams only belong together if this is the same.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StreamId {
    pub format: String,
    pub modified: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Container {
    Mp4,
    WebM,
}

#[derive(Clone, Debug, Default)]
pub struct Details {
    pub title: String,
    pub channel: String,
    pub channel_id: String,
    pub info: Info,
    // Nothing when comments are turned off.
    pub comments: Option<String>,
    // What couldn't be asked for, in words for the person.
    pub missing: Vec<String>,
}

// What other viewers say about videos. It only asks for what the person has switched on.
pub trait Community: Send + Sync + 'static {
    // `length` is in seconds.
    fn notes<'a>(&'a self, id: VideoId, title: &'a str, length: f64) -> BoxFuture<'a, CommunityNotes>;
}

#[derive(Clone, Debug, Default)]
pub struct CommunityNotes {
    pub segments: Vec<SavedSegment>,
    pub dislikes: Option<u64>,
    pub better_title: Option<String>,
}
