use std::collections::HashMap;
use std::time::{Duration, Instant};

use anyhow::Result;
use ferristube_innertube::KnownVideo;
use ferristube_link::{Device, VideoId};

use crate::backend::Backend;

const MAX_TITLES: usize = 64;
// Another device can say as many videos as it likes, and YouTube is asked with this person's account.
const MOST_ASKED: usize = 60;
const ASKED_IN: Duration = Duration::from_secs(60);

// What the videos of other devices are, as those only say IDs.
pub struct Titles<T> {
    // Nothing inside while YouTube is asked, or if it had no answer.
    known: HashMap<VideoId, Option<T>>,
    asked: usize,
    asked_since: Instant,
}

impl<T> Default for Titles<T> {
    fn default() -> Self {
        Self { known: HashMap::new(), asked: 0, asked_since: Instant::now() }
    }
}

impl<T> Titles<T> {
    pub fn get(&self, id: VideoId) -> Option<&T> {
        self.known.get(&id)?.as_ref()
    }

    // A download isn't among them, as YouTube shouldn't hear of it.
    pub fn playing_on(all: &[Device]) -> impl Iterator<Item = VideoId> {
        let playing = all.iter().filter_map(|device| device.playback.as_ref());
        playing.filter(|playback| playback.download.is_none()).map(|playback| playback.video.id)
    }

    // Those that nobody has asked for yet. They count as asked for from now on.
    pub fn missing(&mut self, playing: &[VideoId]) -> Vec<VideoId> {
        if self.known.len() > MAX_TITLES {
            self.known.retain(|id, _| playing.contains(id));
        }
        if self.asked_since.elapsed() > ASKED_IN {
            (self.asked, self.asked_since) = (0, Instant::now());
        }
        let mut missing = Vec::new();
        for id in playing {
            if !self.known.contains_key(id) && self.asked < MOST_ASKED {
                self.asked += 1;
                self.known.insert(*id, None);
                missing.push(*id);
            }
        }
        missing
    }

    pub fn learn(&mut self, id: VideoId, about: T) {
        self.known.insert(id, Some(about));
    }

    // `is_signed_out` keeps it from the account.
    pub fn ask(
        backend: &Backend,
        id: VideoId,
        is_signed_out: bool,
    ) -> impl Future<Output = Result<KnownVideo>> + use<T> {
        let youtube = backend.youtube.clone();
        backend.run(async move {
            match is_signed_out {
                true => youtube.video_card_signed_out(id.as_str()).await,
                false => youtube.video_card(id.as_str()).await,
            }
        })
    }
}
