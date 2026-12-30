use std::sync::Arc;

use ferristube_backend::tools::Tools;
use ferristube_downloads::{Community, CommunityNotes, SavedSegment, VideoId};
use ferristube_extension::Segment;
use futures::FutureExt;
use futures::future::{BoxFuture, join};
use parking_lot::RwLock;

// Asks the extensions that are switched on about a video that downloads.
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
                better_title: better_title.or_else(|| tools.title(title)),
            }
        }
        .boxed()
    }
}
