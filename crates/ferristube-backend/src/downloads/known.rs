use std::collections::HashMap;
use std::sync::Arc;

use ferristube_downloads::{Item, Snapshot, State, VideoId};

use super::can_resume;

// The newest snapshot, with a quick way to one of its downloads.
#[derive(Default)]
pub struct KnownDownloads {
    snapshot: Arc<Snapshot>,
    places: HashMap<VideoId, usize>,
}

impl KnownDownloads {
    pub fn show(&mut self, snapshot: Arc<Snapshot>) {
        self.places = snapshot.items.iter().enumerate().map(|(place, item)| (item.id, place)).collect();
        self.snapshot = snapshot;
    }

    pub fn snapshot(&self) -> &Arc<Snapshot> {
        &self.snapshot
    }

    pub fn item(&self, id: VideoId) -> Option<&Arc<Item>> {
        self.snapshot.items.get(*self.places.get(&id)?)
    }

    pub fn find(&self, video_id: &str) -> Option<&Arc<Item>> {
        self.item(video_id.parse().ok()?)
    }

    pub fn is_downloaded(&self, video_id: &str) -> bool {
        self.find(video_id).is_some_and(|item| matches!(item.state, State::Finished(_)))
    }

    // Whether a click on a button for the video asks for a download, or else shows the one there is.
    pub fn can_order(&self, video_id: &str) -> bool {
        self.find(video_id).is_none_or(|item| matches!(item.state, State::Failed(_)))
    }

    // The running one goes last, or the next one would start meanwhile.
    pub fn to_pause(&self) -> Vec<VideoId> {
        let all = |is_running: bool| {
            self.snapshot.items.iter().filter(move |item| match item.state {
                State::Waiting => !is_running,
                State::Downloading { .. } => is_running,
                _ => false,
            })
        };
        all(false).chain(all(true)).map(|item| item.id).collect()
    }

    pub fn to_resume(&self) -> Vec<VideoId> {
        self.snapshot.items.iter().filter(|item| can_resume(item)).map(|item| item.id).collect()
    }
}
