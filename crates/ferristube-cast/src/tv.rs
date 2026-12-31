use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

use ferristube_link::{Playback, Queue};

use crate::screen::ScreenId;

// Stays the same while the app runs, also when a TV is found again.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TvId(u64);

impl TvId {
    pub(crate) fn linked(screen: &ScreenId) -> Self {
        Self::of(&("linked", screen))
    }

    pub(crate) fn found(key: &str) -> Self {
        Self::of(&("found", key))
    }

    fn of(what: &impl Hash) -> Self {
        let mut hasher = DefaultHasher::new();
        what.hash(&mut hasher);
        Self(hasher.finish())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Tv {
    pub id: TvId,
    pub name: Arc<str>,
    // By a code, and remembered. The others were found on the network just now.
    pub is_linked: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Connecting,
    Connected,
    // It was there, and will be again if nothing else goes wrong.
    Reconnecting,
}

// The TV that is controlled from here.
#[derive(Clone, Debug)]
pub struct Connection {
    pub tv: Tv,
    pub stage: Stage,
    pub playback: Option<Playback>,
    // Whether the TV has said itself what it plays, since the connection is there.
    pub has_answered: bool,
    pub queue: Queue,
    // Some leave the volume to their own remote control and never say it.
    pub has_volume: bool,
    // The TV shows an ad that YouTube lets people skip now.
    pub can_skip_ad: bool,
}
