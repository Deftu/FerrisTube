use std::sync::Arc;

use serde_json::Value;
use url::Url;

use crate::format::{AudioFormat, Source};
use crate::json::array;

// One of the languages of a video. Videos with only one don't list it.
#[derive(Clone, Debug, PartialEq)]
pub struct AudioTrack {
    // The same as `AudioFormat::track`.
    pub id: Arc<str>,
    pub name: String,
    // YouTube's choice for this person, which can be a dub.
    pub is_default: bool,
    pub is_original: bool,
    pub is_auto_dubbed: bool,
    // Says what can be seen, for blind people.
    pub is_descriptive: bool,
}

impl AudioTrack {
    // Only the tracks of `playable`.
    pub(crate) fn read_all(streaming: &Value, playable: &[AudioFormat]) -> Vec<Self> {
        let mut tracks: Vec<Self> = Vec::new();
        for format in array(&streaming["adaptiveFormats"]) {
            let Some(id) = format["audioTrack"]["id"].as_str() else { continue };
            let is_known = tracks.iter().any(|track| &*track.id == id);
            let is_playable = || playable.iter().any(|audio| audio.track.as_deref() == Some(id));
            if !is_known && is_playable() {
                tracks.push(Self::read(id, format));
            }
        }
        if !tracks.iter().any(|track| track.is_original) {
            for track in &mut tracks {
                track.is_original = !track.is_auto_dubbed && track.name.to_lowercase().contains("original");
            }
        }
        tracks
    }

    fn read(id: &str, format: &Value) -> Self {
        let track = &format["audioTrack"];
        let content = content(format);
        // The website's player tells them apart by the number at the end of the id.
        let number = id.rsplit_once('.').map(|(_, number)| number);
        let is = |name: &str, of_id: &str| match &content {
            Some(content) => content == name,
            None => number == Some(of_id),
        };
        Self {
            id: id.into(),
            name: track["displayName"].as_str().unwrap_or(id).to_owned(),
            is_default: track["audioIsDefault"].as_bool().unwrap_or(false),
            is_original: is("original", "4"),
            is_auto_dubbed: is("dubbed-auto", "10") || track["isAutoDubbed"] == true,
            is_descriptive: is("descriptive", "2"),
        }
    }
}

// Reads "original" from the "acont=original:lang=en" in the stream's address.
fn content(format: &Value) -> Option<String> {
    let url = Url::parse(&Source::read(format)?.url).ok()?;
    let (_, tags) = url.query_pairs().find(|(name, _)| name == "xtags")?;
    tags.split(':').find_map(|tag| tag.strip_prefix("acont=")).map(str::to_owned)
}
