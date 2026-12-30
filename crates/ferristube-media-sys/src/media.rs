use std::time::Duration;

// What plays, as the system shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct Media {
    pub title: String,
    pub channel: Option<String>,
    pub is_live: bool,
    pub is_playing: bool,
    // Where it is when this is passed on. The system counts on from there by itself.
    pub position: Duration,
    // Nothing if it has no end, or none that anyone may know.
    pub length: Option<Duration>,
    pub speed: f64,
    pub buttons: Buttons,
}

// The ones that would do something now, besides play and pause.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Buttons {
    pub has_next: bool,
    pub has_previous: bool,
    pub can_seek: bool,
}

// The file as it is, since every system reads these kinds by itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Picture {
    Jpeg(Vec<u8>),
    Png(Vec<u8>),
}

impl Picture {
    // Nothing if it's of another kind.
    pub fn new(file: Vec<u8>) -> Option<Self> {
        match file.as_slice() {
            [0xff, 0xd8, 0xff, ..] => Some(Self::Jpeg(file)),
            [0x89, b'P', b'N', b'G', ..] => Some(Self::Png(file)),
            _ => None,
        }
    }

    pub fn file(&self) -> &[u8] {
        match self {
            Self::Jpeg(file) | Self::Png(file) => file,
        }
    }
}

// From a key, a headset or the system's own buttons. On a phone, also from an app that wants to be heard. Times are in
// seconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Press {
    Play,
    // Also when a phone's headphones are pulled out.
    Pause,
    Toggle,
    Next,
    Previous,
    SeekBy(f64),
    SeekTo(f64),
    Stop,
}
