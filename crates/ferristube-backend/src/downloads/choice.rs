use std::path::PathBuf;

use ferristube_downloads::{AudioChoice, CaptionChoice, Choice, Quality};
use gpui::SharedString;
use serde::{Deserialize, Serialize};

pub const NOTICE: &str = "YouTube doesn't authorize downloads made with FerrisTube. You're responsible for what you \
                          download and how you use it.";

const ROWS: [u32; 7] = [u32::MAX, 2160, 1440, 1080, 720, 480, 360];

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedDownloads {
    // Nothing for the usual one.
    pub folder: Option<PathBuf>,
    // Nothing asks every time.
    pub quality: Option<Quality>,
    pub takes_original_audio: bool,
    pub has_captions: bool,
    pub has_comments: bool,
    // Whether an export gets a file with the details beside it.
    pub exports_details: bool,
    pub has_accepted_notice: bool,
}

impl Default for SavedDownloads {
    fn default() -> Self {
        Self {
            folder: None,
            quality: None,
            takes_original_audio: false,
            has_captions: true,
            has_comments: false,
            exports_details: false,
            has_accepted_notice: false,
        }
    }
}

impl SavedDownloads {
    pub fn choice(&self) -> Option<Choice> {
        self.quality.clone().map(|quality| self.choice_of(quality))
    }

    pub fn choice_of(&self, quality: Quality) -> Choice {
        Choice {
            quality,
            audio: if self.takes_original_audio { AudioChoice::Original } else { AudioChoice::Default },
            captions: if self.has_captions { CaptionChoice::Default } else { CaptionChoice::None },
        }
    }
}

// What can be picked for any video.
pub fn qualities() -> impl Iterator<Item = Quality> {
    ROWS.into_iter().map(Quality::UpTo).chain([Quality::AudioOnly])
}

pub fn quality_name(quality: &Quality) -> SharedString {
    match quality {
        Quality::Exact(label) => label.clone().into(),
        Quality::UpTo(u32::MAX) => "Best available".into(),
        Quality::UpTo(rows) => format!("Up to {rows}p").into(),
        Quality::AudioOnly => "Audio only".into(),
    }
}
