use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Look {
    pub style: Style,
    pub colors: Colors,
    #[serde(rename = "picture")]
    pub has_picture: bool,
    #[serde(rename = "channel")]
    pub has_channel: bool,
    #[serde(rename = "progress")]
    pub has_progress: bool,
    // In seconds since the video was paused.
    #[serde(rename = "fade")]
    pub fades_after: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Style {
    Card,
    Bar,
    Text,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Colors {
    Dark,
    Light,
    // Only the text, with a shadow around it.
    Clear,
}

impl Style {
    // What the page is made for, in pixels. It fits into any other size too.
    pub const fn size(self) -> (u32, u32) {
        match self {
            Self::Card => (600, 140),
            Self::Bar => (800, 56),
            Self::Text => (600, 96),
        }
    }
}
