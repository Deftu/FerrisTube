use serde::{Deserialize, Serialize};

use crate::command::Command;
use crate::playback::{Playback, Queue};
use crate::sign_in::{Cookies, SignInProblem};
use crate::wire::unix_millis;

// Raised when something changes that older versions would get wrong. New kinds don't need it: they're ignored.
pub const VERSION: u16 = 1;
pub const OLDEST_VERSION: u16 = 1;

// The first thing both sides say.
#[derive(Debug, Serialize, Deserialize)]
pub struct Hello {
    pub version: u16,
    pub oldest: u16,
    pub name: String,
    // Older versions don't say it.
    #[serde(default)]
    pub abilities: Option<Abilities>,
    // By its own clock, in milliseconds since 1970.
    #[serde(default)]
    pub time: u64,
}

// What a device can do for the others.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Abilities {
    // Takes over videos, and does what it's told about them.
    pub plays: bool,
    // Signs in for a device that asks for it.
    pub signs_in: bool,
    // Can be called. One that can't says nothing on the network either: it only listens, and calls the others itself.
    // That's for devices that come into the networks of strangers.
    pub answers: bool,
    // Its volume can be changed from elsewhere.
    pub has_volume: bool,
}

// What older versions can do.
impl Default for Abilities {
    fn default() -> Self {
        Self { plays: true, signs_in: false, answers: true, has_volume: true }
    }
}

impl Hello {
    pub fn new(name: String, abilities: Abilities) -> Self {
        Self { version: VERSION, oldest: OLDEST_VERSION, name, abilities: Some(abilities), time: unix_millis() }
    }

    pub fn is_understood(&self) -> bool {
        self.version >= OLDEST_VERSION && VERSION >= self.oldest
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Welcome {
    // The connection with the highest one is the one in use.
    pub turn: u64,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Envelope {
    // The sender's clock. Only good for telling how much longer one message took than another.
    pub sent_at: u64,
    #[serde(flatten)]
    pub message: Message,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Message {
    Name {
        name: String,
    },
    State {
        playback: Option<Playback>,
    },
    Queue {
        queue: Queue,
    },
    Command {
        command: Command,
    },
    // "Go on with what I play."
    Offer {
        handover: u64,
    },
    // "Stop, I go on with it."
    Ask {
        handover: u64,
    },
    // "I stopped, this is where."
    Give {
        handover: u64,
        playback: Playback,
        queue: Queue,
    },
    Took {
        handover: u64,
    },
    Decline {
        handover: u64,
    },
    // "Sign in for me." With a promise about the random part that comes later.
    SignInAsk {
        request: u64,
        commitment: [u8; 32],
    },
    SignInShow {
        request: u64,
        random: [u8; 32],
    },
    SignInReveal {
        request: u64,
        random: [u8; 32],
    },
    // "My person says that the number is right."
    SignInAgree {
        request: u64,
    },
    // The only message that ever has cookies: those of a session that was made for the device it goes to.
    SignInGive {
        request: u64,
        cookies: Cookies,
    },
    SignInDone {
        request: u64,
        is_accepted: bool,
    },
    SignInEnd {
        request: u64,
        problem: SignInProblem,
    },
    #[serde(other)]
    Unknown,
}

impl Message {
    pub fn is_valid(&self) -> bool {
        match self {
            // The numbers inside a playback are checked when it's read.
            Self::Queue { queue } | Self::Give { queue, .. } => queue.is_valid(),
            Self::Command { command } => command.is_valid(),
            Self::SignInGive { cookies, .. } => cookies.is_valid(),
            Self::Unknown => false,
            _ => true,
        }
    }

    pub fn is_replaceable(&self) -> bool {
        match self {
            Self::State { .. } | Self::Queue { .. } => true,
            Self::Command { command } => command.is_replaceable(),
            _ => false,
        }
    }

    pub fn replaces(&self, earlier: &Self) -> bool {
        match (self, earlier) {
            (Self::State { .. }, Self::State { .. }) | (Self::Queue { .. }, Self::Queue { .. }) => true,
            (Self::Command { command }, Self::Command { command: earlier }) => command.replaces(earlier),
            _ => false,
        }
    }
}
