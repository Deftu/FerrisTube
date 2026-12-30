use std::path::{Component, Path};
use std::time::Duration;

use ferristube_innertube::SphereFormat;
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::choice::Choice;
use crate::info::SharedInfo;
use crate::problem::Problem;
use crate::site::{Container, StreamId};
use crate::video_id::VideoId;

pub const VERSION: u32 = 2;

const DAY: Duration = Duration::from_secs(24 * 60 * 60);
const LONGEST_WAIT: u32 = 30;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Manifest {
    pub version: u32,
    pub id: VideoId,
    pub stage: Stage,
    pub choice: Choice,
    pub added: Timestamp,
    pub title: String,
    pub channel: String,
    pub channel_id: String,
    pub info: SharedInfo,
    pub duration: f64,
    pub loudness_db: Option<f64>,
    pub audio_track: Option<AudioInfo>,
    // False makes the next chance load everything about the video again.
    pub has_details: bool,
    pub wants_comments: bool,
    // The person knows what YouTube warns of before this video.
    #[serde(default)]
    pub has_agreed: bool,
    // How often in a row that failed after the download was finished, and the last time.
    pub tries: u32,
    pub tried: Option<Timestamp>,
    pub video: Option<MediaFile>,
    pub audio: Option<MediaFile>,
    pub thumbnail: Option<String>,
    pub captions: Vec<CaptionFile>,
    // Extras that didn't load, in words for the person.
    pub missing: Vec<String>,
    // What everything but the video and the sound takes up, in bytes.
    pub extras_size: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    // Also while it downloads, so that it goes on after a crash.
    Waiting,
    Paused(Option<Problem>),
    Failed(Problem),
    Finished(Timestamp),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AudioInfo {
    pub track: Option<String>,
    pub name: Option<String>,
    pub language: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MediaFile {
    pub name: String,
    // The quality, like "1080p60". Nothing for sound.
    pub label: Option<String>,
    // Set if the picture goes all around the person.
    #[serde(default)]
    pub sphere: Option<SphereFormat>,
    pub stream: StreamId,
    pub container: Container,
    pub size: Option<u64>,
    // This many bytes are safely on disk. The file can be longer after a crash, with a damaged end.
    pub saved: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CaptionInfo {
    pub id: String,
    pub name: String,
    pub language: String,
    pub is_auto_generated: bool,
    pub is_right_to_left: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CaptionFile {
    pub file: String,
    #[serde(flatten)]
    pub info: CaptionInfo,
}

impl Manifest {
    pub fn new(id: VideoId, choice: Choice, title: String, channel: String) -> Self {
        Self {
            version: VERSION,
            id,
            stage: Stage::Waiting,
            choice,
            added: Timestamp::now(),
            title,
            channel,
            channel_id: String::new(),
            info: SharedInfo::default(),
            duration: 0.0,
            loudness_db: None,
            audio_track: None,
            has_details: false,
            wants_comments: false,
            has_agreed: false,
            tries: 0,
            tried: None,
            video: None,
            audio: None,
            thumbnail: None,
            captions: Vec::new(),
            missing: Vec::new(),
            extras_size: 0,
        }
    }

    // The largest first.
    pub fn files(&self) -> impl Iterator<Item = &str> {
        self.video.iter().chain(&self.audio).map(|media| &*media.name).chain(self.extras())
    }

    pub fn extras(&self) -> impl Iterator<Item = &str> {
        let captions = self.captions.iter().map(|caption| &*caption.file);
        self.thumbnail.as_deref().into_iter().chain(captions).chain(self.info.files())
    }

    pub fn saved(&self) -> u64 {
        let media = self.video.iter().chain(&self.audio).map(|media| media.saved);
        media.fold(self.extras_size, u64::saturating_add)
    }

    // Nothing until YouTube has answered.
    pub fn size(&self) -> Option<u64> {
        self.audio.as_ref()?;
        let mut media = self.video.iter().chain(&self.audio).map(|media| media.size);
        media.try_fold(self.extras_size, |sum, size| Some(sum.saturating_add(size?)))
    }

    // Whether it's worth asking YouTube about the video again. Each failure doubles the wait.
    pub fn is_due(&self, now: Timestamp) -> bool {
        let lacks_something = !self.has_details || self.title.is_empty() || !self.missing.is_empty();
        let days = 1_u32.checked_shl(self.tries.saturating_sub(1)).unwrap_or(LONGEST_WAIT).min(LONGEST_WAIT);
        // A clock that was wrong can have left a time in the future.
        let is_rested = |tried: Timestamp| tried > now || now.duration_since(tried).unsigned_abs() >= DAY * days;
        lacks_something && matches!(self.stage, Stage::Finished(_)) && self.tried.is_none_or(is_rested)
    }

    // Nothing if this isn't how the first version wrote it.
    pub fn adopt_first_version(value: &mut Value) -> Option<()> {
        let fields = value.as_object_mut()?;
        let mut take = |name| fields.remove(name);
        let info = json!({
            "description": {"text": take("description")?, "links": []},
            "date": take("date")?,
            "chapters": take("chapters")?,
        });
        let added = json!({
            "version": VERSION,
            "info": info,
            "has_details": false,
            "wants_comments": false,
            "tries": 0,
            "tried": null,
            "extras_size": 0,
        });
        fields.extend(added.as_object()?.clone());
        Some(())
    }

    pub fn is_sound(&self, id: VideoId) -> bool {
        self.id == id && self.duration.is_finite() && self.files().all(is_plain_name)
    }
}

// The manifest is only a file, and what it names gets deleted.
pub fn is_plain_name(name: &str) -> bool {
    let is_plain = name.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.'));
    let mut parts = Path::new(name).components();
    is_plain && matches!((parts.next(), parts.next()), (Some(Component::Normal(_)), None)) && !name.ends_with('.')
}
