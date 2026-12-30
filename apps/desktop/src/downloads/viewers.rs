use std::sync::Arc;

use ferristube_downloads::{Community, CommunityNotes, SavedSegment, VideoId};
use ferristube_extension::Segment;
use futures::FutureExt;
use futures::future::{BoxFuture, join};
use parking_lot::RwLock;

use crate::extensions::Active;

// Asks the extensions that are switched on about a video that downloads.
pub struct Viewers(RwLock<Arc<Active>>);

impl Viewers {
    pub fn new(active: Arc<Active>) -> Arc<Self> {
        Arc::new(Self(RwLock::new(active)))
    }

    pub fn set(&self, active: Arc<Active>) {
        *self.0.write() = active;
    }
}

impl Community for Viewers {
    fn notes<'a>(&'a self, id: VideoId, title: &'a str, length: f64) -> BoxFuture<'a, CommunityNotes> {
        let active = self.0.read().clone();
        async move {
            let length = Some(length).filter(|length| *length > 0.0);
            let (extras, branding) = join(active.video(id.as_str(), length), active.branding(id.as_str())).await;
            let branding = branding.inspect_err(|error| log::warn!("no better title for {id}: {error:#}"));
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
                better_title: better_title.or_else(|| active.title(title)),
            }
        }
        .boxed()
    }
}
