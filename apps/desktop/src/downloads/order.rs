use gpui::SharedString;

use crate::queue::Queued;

// What the person wants to download.
#[derive(Clone)]
pub enum ListOrder {
    Video(VideoOrder),
    Playlist(PlaylistOrder),
}

#[derive(Clone)]
pub struct VideoOrder {
    pub video_id: SharedString,
    // Empty if it isn't known yet.
    pub title: SharedString,
    pub channel: SharedString,
    // Known to be neither private nor unlisted, or uncovered by the person.
    pub is_public: bool,
}

#[derive(Clone)]
pub struct PlaylistOrder {
    pub id: String,
    pub title: SharedString,
    pub videos: Vec<VideoOrder>,
    // How many of the playlist's videos can't be downloaded, by reason.
    pub live: usize,
    pub unavailable: usize,
    // For `YouTube::more_playlist`, if there are more.
    pub next: Option<String>,
}

impl PlaylistOrder {
    pub fn push(&mut self, video: &Queued) {
        // Only private and deleted ones have no length.
        let is_there = video.facts.as_deref().is_some_and(|facts| facts.length.is_some() || facts.is_live);
        match VideoOrder::new(video) {
            _ if !is_there => self.unavailable += 1,
            Some(order) => self.videos.push(order),
            None => self.live += 1,
        }
    }
}

impl VideoOrder {
    // Nothing for a live stream or a premiere.
    pub fn new(video: &Queued) -> Option<Self> {
        let facts = video.facts.as_deref();
        if facts.is_some_and(|facts| !has_length(facts.is_live, facts.length.as_deref())) {
            return None;
        }
        Some(Self {
            video_id: video.video_id.clone(),
            title: facts.map(|facts| facts.title.clone()).unwrap_or_default(),
            channel: facts.and_then(|facts| facts.channel.clone()).unwrap_or_default(),
            is_public: facts.is_some_and(|facts| facts.is_public),
        })
    }
}

// The length of a premiere is a word.
fn has_length(is_live: bool, length: Option<&str>) -> bool {
    !is_live && length.is_none_or(|length| length.starts_with(char::is_numeric) || length == "SHORTS")
}
