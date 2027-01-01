use std::sync::Arc;

use anyhow::Result;
use ferristube_downloads::{Community, CommunityNotes, SavedSegment, VideoId};
use ferristube_extension::{Branding, Segment, VideoExtras};
use ferristube_log::Video;
use futures::FutureExt;
use futures::future::{BoxFuture, join};
use parking_lot::RwLock;

use crate::tools::Tools;

// What is saved of the answers about a video. `other_title` is asked if nobody has suggested one.
pub fn notes_of(
    id: VideoId,
    extras: VideoExtras,
    branding: Result<Option<Branding>>,
    other_title: impl FnOnce() -> Option<String>,
) -> CommunityNotes {
    let branding = branding.inspect_err(|error| log::warn!("no better title for {}: {error:#}", Video(id.as_str())));
    let better_title = branding.ok().flatten().and_then(|branding| branding.title);
    let segment = |segment: Segment| SavedSegment {
        id: segment.id,
        name: segment.name.to_owned(),
        start: segment.range.start,
        end: segment.range.end,
    };
    CommunityNotes {
        segments: extras.segments.into_iter().map(segment).collect(),
        dislikes: extras.dislikes.map(|votes| votes.dislikes),
        better_title: better_title.or_else(other_title),
    }
}

// Asks the tools that are switched on about a video that downloads.
pub struct Viewers(RwLock<Arc<Tools>>);

impl Viewers {
    pub fn new(tools: Arc<Tools>) -> Arc<Self> {
        Arc::new(Self(RwLock::new(tools)))
    }

    pub fn set(&self, tools: Arc<Tools>) {
        *self.0.write() = tools;
    }
}

impl Community for Viewers {
    fn notes<'a>(&'a self, id: VideoId, title: &'a str, length: f64) -> BoxFuture<'a, CommunityNotes> {
        let tools = self.0.read().clone();
        async move {
            let length = Some(length).filter(|length| *length > 0.0);
            let (extras, branding) = join(tools.video(id.as_str(), length), tools.branding(id.as_str())).await;
            notes_of(id, extras, branding, || tools.title(title))
        }
        .boxed()
    }
}
