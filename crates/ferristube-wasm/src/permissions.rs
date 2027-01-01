use std::ops::Not;

use serde::{Deserialize, Serialize};

use crate::additions::Additions;
use crate::site::Site;

// Where an extension can show something.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Slot {
    // Cards in a corner of the picture, and spots on it.
    Video,
    // Cards beside or below the video.
    Beside,
    // Markers on the progress bar.
    Bar,
}

impl Slot {
    pub fn name(self) -> &'static str {
        match self {
            Self::Video => "video",
            Self::Beside => "beside",
            Self::Bar => "bar",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Permissions {
    pub playing: bool,
    pub control: bool,
    pub pages: bool,
    // An older FerrisTube can't read what is installed if this is there.
    #[serde(skip_serializing_if = "Not::not")]
    pub picture: bool,
    // To the request for a video. The same goes for it.
    #[serde(skip_serializing_if = "Additions::is_empty")]
    pub request: Additions,
    pub sites: Vec<Site>,
    // Of the ones for cards, the first is where they go until the person moves them.
    pub slots: Vec<Slot>,
}

impl Default for Permissions {
    fn default() -> Self {
        Self {
            playing: false,
            control: false,
            pages: false,
            picture: false,
            request: Additions::default(),
            sites: Vec::new(),
            slots: vec![Slot::Beside],
        }
    }
}

impl Permissions {
    // One line for each, to show before installing.
    pub fn in_words(&self) -> Vec<String> {
        let mut words = Vec::new();
        if self.playing {
            words.push("Can see what you watch, with its chapters and captions".to_owned());
        }
        if self.picture {
            words.push("Can see parts of the video".to_owned());
        }
        if self.control {
            words.push(
                "Can see and control what plays: pause, seek, mute, and skip or replace what comes next".to_owned(),
            );
        }
        if self.pages {
            words.push("Can see and change the lists of videos on pages".to_owned());
        }
        if !self.request.is_empty() {
            words.push("Can add to what FerrisTube sends YouTube for each video".to_owned());
        }
        if self.slots.contains(&Slot::Video) {
            words.push("Can show things on the video".to_owned());
        }
        words.extend(self.sites.iter().map(|site| format!("Can connect to {site}")));
        words
    }

    // What a person might not expect from the lines above.
    pub fn notes(&self) -> impl Iterator<Item = String> {
        let next = "What comes next can be a video or an ad. The extension hears of each one before it plays, and can keep \
                    it from playing.";
        let added = (!self.request.is_empty()).then(|| {
            let added = self.request.in_words();
            format!(
                "It adds {added}. YouTube sees this, together with your account if you're signed in, and can answer \
                 differently or refuse a video."
            )
        });
        let known = self.control.then_some(next).into_iter().map(str::to_owned);
        known.chain(added).chain(self.warning().map(str::to_owned))
    }

    // What they mean together.
    fn warning(&self) -> Option<&'static str> {
        if self.sites.is_empty() {
            return None;
        }
        if self.picture {
            return Some(
                "The sites it connects to can find out what you watch. It could also send them the parts of the video \
                 that it sees.",
            );
        }
        let sees = self.playing || self.control || self.pages;
        sees.then_some("The sites it connects to can find out what you watch.")
    }

    // What this one has and `other` doesn't.
    pub fn beyond(&self, other: &Self) -> Self {
        Self {
            playing: self.playing && !other.playing,
            control: self.control && !other.control,
            pages: self.pages && !other.pages,
            picture: self.picture && !other.picture,
            request: self.request.beyond(&other.request),
            sites: self.sites.iter().filter(|site| !other.sites.contains(site)).cloned().collect(),
            slots: self.slots.iter().filter(|slot| !other.slots.contains(slot)).copied().collect(),
        }
    }

    // Whether there is nothing that a person would want to know.
    pub fn is_empty(&self) -> bool {
        self.in_words().is_empty()
    }
}
