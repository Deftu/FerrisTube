use serde::{Deserialize, Serialize};

const MAX: usize = 200;
const SLOWEST: f64 = 0.25;
const FASTEST: f64 = 2.0;

// "Always play this channel at 1.5x"
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChannelSpeed {
    pub channel: String,
    pub name: String,
    pub speed: f64,
}

// The newest last.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ChannelSpeeds(Vec<ChannelSpeed>);

impl ChannelSpeeds {
    pub fn all(&self) -> impl DoubleEndedIterator<Item = &ChannelSpeed> {
        self.0.iter().filter(|kept| (SLOWEST..=FASTEST).contains(&kept.speed))
    }

    pub fn of(&self, channel: &str) -> Option<f64> {
        self.all().find(|kept| kept.channel == channel).map(|kept| kept.speed)
    }

    // The oldest ones make room.
    pub fn keep(&mut self, new: ChannelSpeed) {
        self.forget(&new.channel);
        self.0.push(new);
        let extra = self.0.len().saturating_sub(MAX);
        self.0.drain(..extra);
    }

    // It stays where it is in the list.
    pub fn change(&mut self, channel: &str, speed: f64) {
        if let Some(kept) = self.0.iter_mut().find(|kept| kept.channel == channel) {
            kept.speed = speed.clamp(SLOWEST, FASTEST);
        }
    }

    pub fn forget(&mut self, channel: &str) {
        self.0.retain(|kept| kept.channel != channel);
    }
}
