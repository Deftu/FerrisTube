use serde::{Deserialize, Serialize};

use crate::problem::{Problem, ProblemKind};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Choice {
    pub quality: Quality,
    pub audio: AudioChoice,
    pub captions: CaptionChoice,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Quality {
    // A `VideoOffer::label`.
    Exact(String),
    // The best one up to this many rows, for a list of videos.
    UpTo(u32),
    AudioOnly,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AudioChoice {
    Default,
    Original,
    // An `AudioOffer::track`.
    Track(String),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CaptionChoice {
    None,
    // The ones YouTube would show with the audio track.
    Default,
    // `CaptionOffer::id`s.
    These(Vec<String>),
}

impl Choice {
    pub fn new(quality: Quality) -> Self {
        Self { quality, audio: AudioChoice::Default, captions: CaptionChoice::Default }
    }
}

// What can be downloaded of a video.
#[derive(Clone, Debug, Default)]
pub struct Offer {
    pub title: String,
    pub duration: f64,
    // Best first.
    pub videos: Vec<VideoOffer>,
    pub audios: Vec<AudioOffer>,
    pub captions: Vec<CaptionOffer>,
}

#[derive(Clone, Debug)]
pub struct VideoOffer {
    // Reads like "1080p60".
    pub label: String,
    pub quality: u32,
    pub is_premium: bool,
    pub size: Option<u64>,
}

#[derive(Clone, Debug, Default)]
pub struct AudioOffer {
    // Nothing if the video has only one language.
    pub track: Option<String>,
    pub name: Option<String>,
    pub language: Option<String>,
    pub is_default: bool,
    pub is_original: bool,
    pub is_auto_dubbed: bool,
    pub loudness_db: Option<f64>,
    pub size: Option<u64>,
    // The `CaptionOffer::id`s of `CaptionChoice::Default`.
    pub captions: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct CaptionOffer {
    pub id: String,
    pub name: String,
    pub language: String,
    pub is_auto_generated: bool,
    pub is_right_to_left: bool,
}

impl Offer {
    // Without captions and the picture, which are small.
    pub fn size(&self, choice: &Choice) -> Option<u64> {
        let audio = self.audio(&choice.audio).ok()?.size?;
        match self.video(&choice.quality).ok()? {
            Some(video) => Some(video.size? + audio),
            None => Some(audio),
        }
    }

    // Nothing if only the sound is wanted.
    pub(crate) fn video(&self, quality: &Quality) -> Result<Option<&VideoOffer>, Problem> {
        let regular = || self.videos.iter().filter(|video| !video.is_premium);
        let video = match quality {
            Quality::AudioOnly => return Ok(None),
            Quality::Exact(label) => self.videos.iter().find(|video| video.label == *label),
            Quality::UpTo(rows) => {
                regular().find(|video| video.quality <= *rows).or_else(|| regular().min_by_key(|video| video.quality))
            }
        };
        let gone = || Problem::new(ProblemKind::ChoiceUnavailable, "This video doesn't have the quality you picked.");
        video.map(Some).ok_or_else(gone)
    }

    pub(crate) fn audio(&self, choice: &AudioChoice) -> Result<&AudioOffer, Problem> {
        let default = || self.audios.iter().find(|audio| audio.is_default).or_else(|| self.audios.first());
        let audio = match choice {
            AudioChoice::Default => default(),
            AudioChoice::Original => self.audios.iter().find(|audio| audio.is_original).or_else(default),
            AudioChoice::Track(id) => self.audios.iter().find(|audio| audio.track.as_ref() == Some(id)),
        };
        audio.ok_or_else(|| {
            Problem::new(ProblemKind::ChoiceUnavailable, "This video doesn't have the audio track you picked.")
        })
    }

    pub(crate) fn captions<'a>(
        &'a self,
        choice: &'a CaptionChoice,
        audio: &'a AudioOffer,
    ) -> impl Iterator<Item = &'a CaptionOffer> {
        let wanted = match choice {
            CaptionChoice::None => &[][..],
            CaptionChoice::Default => &audio.captions,
            CaptionChoice::These(ids) => ids,
        };
        self.captions.iter().filter(|caption| wanted.contains(&caption.id))
    }
}
