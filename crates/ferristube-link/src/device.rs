use std::fmt::{self, Debug, Display, Formatter};
use std::sync::Arc;
use std::time::SystemTime;

use iroh::EndpointId;
use serde::{Deserialize, Serialize};

use crate::message::Abilities;
use crate::playback::{Playback, Queue};

const MAX_NAME: usize = 40;
const NO_NAME: &str = "Unnamed device";

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct DeviceId(pub(crate) EndpointId);

impl Display for DeviceId {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0.fmt_short())
    }
}

impl Debug for DeviceId {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        Display::fmt(self, f)
    }
}

#[derive(Clone, Debug)]
pub struct Device {
    pub id: DeviceId,
    pub name: Arc<str>,
    pub status: Status,
    // As it said when it was connected last. Nothing if it has an older version.
    pub abilities: Option<Abilities>,
    // What it has open, playing or not. Stays empty while the device is away.
    pub playback: Option<Playback>,
    pub queue: Arc<Queue>,
    // To the day.
    pub last_seen: SystemTime,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Status {
    #[default]
    Away,
    Connected,
    // One of the two needs an update of FerrisTube first.
    OtherVersion,
    // It sent too much or too large things, and is ignored for a while.
    Ignored,
}

// Names come from the other device and end up on the screen.
pub fn clean_name(name: &str) -> String {
    let name = clean(name, MAX_NAME);
    if name.is_empty() { NO_NAME.to_owned() } else { name }
}

// Without what can't be seen or turns the text around.
pub fn clean(text: &str, most: usize) -> String {
    let is_shown = |letter: &char| {
        !letter.is_control()
            && !matches!(letter, '\u{ad}' | '\u{61c}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
    };
    let text: String = text.trim().chars().filter(is_shown).take(most).collect();
    text.trim().to_owned()
}
