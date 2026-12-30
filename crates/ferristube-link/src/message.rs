use serde::{Deserialize, Serialize};

use crate::command::Command;
use crate::playback::{Playback, Queue};

// Raised when something changes that older versions would get wrong. New kinds don't need it: they're ignored.
pub const VERSION: u16 = 1;
pub const OLDEST_VERSION: u16 = 1;

// The first thing both sides say.
#[derive(Debug, Serialize, Deserialize)]
pub struct Hello {
    pub version: u16,
    pub oldest: u16,
    pub name: String,
}

impl Hello {
    pub fn new(name: String) -> Self {
        Self { version: VERSION, oldest: OLDEST_VERSION, name }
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
    #[serde(other)]
    Unknown,
}

impl Message {
    pub fn is_valid(&self) -> bool {
        match self {
            // The numbers inside a playback are checked when it's read.
            Self::Queue { queue } | Self::Give { queue, .. } => queue.is_valid(),
            Self::Command { command } => command.is_valid(),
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
