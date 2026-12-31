use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

// What the person has chosen for the extensions they installed. Which ones there are is kept with their files.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedUserExtensions {
    // Everything they show on the video.
    pub hides_on_video: bool,
    pub each: BTreeMap<String, Preference>,
    // From a backup, for extensions that aren't installed yet.
    pub waiting: BTreeMap<String, Waiting>,
}

// Nobody has checked the options against what the extension has.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Waiting {
    pub preference: Preference,
    pub options: Map<String, Value>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preference {
    // Nothing until the person has moved its cards.
    pub place: Option<CardPlace>,
    pub corner: Option<Corner>,
    pub is_folded_on_video: bool,
    pub is_folded_beside: bool,
    // Its cards on the video come and go with the controls.
    pub fades: bool,
    pub hides_spots: bool,
    // Private and unlisted videos too.
    pub hears_private: bool,
    // Their picture too. Counts only together with the one above.
    pub sees_private: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CardPlace {
    Video,
    Beside,
    Hidden,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Corner {
    TopRight,
    TopLeft,
    BottomLeft,
    BottomRight,
}

impl CardPlace {
    pub fn name(self) -> &'static str {
        match self {
            Self::Video => "On the video",
            Self::Beside => "Beside the video",
            Self::Hidden => "Hidden",
        }
    }
}

impl Corner {
    // In the order in which they fill up.
    pub const ALL: [Self; 4] = [Self::TopRight, Self::TopLeft, Self::BottomLeft, Self::BottomRight];

    pub fn is_top(self) -> bool {
        matches!(self, Self::TopRight | Self::TopLeft)
    }

    pub fn is_left(self) -> bool {
        matches!(self, Self::TopLeft | Self::BottomLeft)
    }

    pub fn nearest(is_top: bool, is_left: bool) -> Self {
        match (is_top, is_left) {
            (true, true) => Self::TopLeft,
            (true, false) => Self::TopRight,
            (false, true) => Self::BottomLeft,
            (false, false) => Self::BottomRight,
        }
    }
}
