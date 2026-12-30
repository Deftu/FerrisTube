use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::playback::{Captions, LOUDEST, MAX_QUEUE, SPEEDS, Video, is_position};
use crate::video_id::VideoId;

// What one device asks another to do. The IDs in it say what the person saw when they pressed the button: if the
// other device has moved on since, the command is about nothing and does nothing.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum Command {
    Play,
    Pause,
    Seek {
        video: VideoId,
        #[serde(with = "as_millis")]
        position: Duration,
    },
    Volume {
        percent: u8,
    },
    Mute {
        is_muted: bool,
    },
    Speed {
        speed: f32,
    },
    Next {
        from: VideoId,
    },
    Previous {
        from: VideoId,
    },
    Captions {
        captions: Option<Captions>,
    },
    Quality {
        height: Option<u16>,
    },
    Open {
        video: Video,
        #[serde(with = "as_millis")]
        position: Duration,
    },
    AddToQueue {
        video: Video,
        // Right after the current video instead of last.
        is_next: bool,
    },
    RemoveFromQueue {
        video: VideoId,
    },
    MoveInQueue {
        video: VideoId,
        to: usize,
    },
    ClearQueue,
    // From a newer version.
    #[serde(other)]
    Unknown,
}

impl Command {
    pub(crate) fn is_valid(&self) -> bool {
        match self {
            Self::Seek { position, .. } | Self::Open { position, .. } => is_position(*position),
            Self::Volume { percent } => *percent <= LOUDEST,
            Self::Speed { speed } => SPEEDS.contains(speed),
            Self::MoveInQueue { to, .. } => *to < MAX_QUEUE,
            Self::Unknown => false,
            _ => true,
        }
    }

    // Dragging a slider makes many of these, and only the last one matters.
    pub(crate) fn is_replaceable(&self) -> bool {
        matches!(self, Self::Seek { .. } | Self::Volume { .. } | Self::Speed { .. })
    }

    pub(crate) fn replaces(&self, earlier: &Self) -> bool {
        match (self, earlier) {
            (Self::Seek { video, .. }, Self::Seek { video: other, .. }) => video == other,
            (Self::Volume { .. }, Self::Volume { .. }) | (Self::Speed { .. }, Self::Speed { .. }) => true,
            _ => false,
        }
    }
}

mod as_millis {
    use std::time::Duration;

    use serde::{Deserialize, Deserializer, Serializer};

    use crate::playback::millis;

    pub fn serialize<S: Serializer>(time: &Duration, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_u64(millis(*time))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Duration, D::Error> {
        u64::deserialize(deserializer).map(Duration::from_millis)
    }
}
