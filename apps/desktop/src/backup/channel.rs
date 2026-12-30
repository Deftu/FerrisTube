use std::collections::HashSet;

use anyhow::Result;
use ferristube_account::Identity;
use ferristube_innertube::YouTube;
use serde::Serialize;

// Far more than anyone is subscribed to. Keeps a damaged file or answer from going on forever.
pub const MAX_CHANNELS: usize = 20_000;
const ID_LENGTH: usize = 24;
const MAX_NAME: usize = 200;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Channel {
    pub id: String,
    pub name: String,
}

// Letters that show nothing, or turn around the text after them.
fn is_hidden(letter: char) -> bool {
    letter.is_control() || matches!(letter, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

impl Channel {
    // Nothing if the ID can't be a channel's.
    pub fn new(id: &str, name: &str) -> Option<Self> {
        if !is_channel_id(id) {
            return None;
        }
        let name: String = name.chars().filter(|letter| !is_hidden(*letter)).take(MAX_NAME).collect();
        let name = name.trim();
        Some(Self { id: id.to_owned(), name: if name.is_empty() { id } else { name }.to_owned() })
    }

    // From an address like youtube.com/channel/UC...
    pub fn at(url: &str, name: &str) -> Option<Self> {
        let id = url.split_once("/channel/")?.1;
        Self::new(id.split(['/', '?', '#']).next()?, name)
    }

    // Every channel that `who` is subscribed to.
    pub async fn subscribed(youtube: &YouTube, who: &Identity) -> Result<Vec<Self>> {
        let (mut channels, mut known, mut next) = (Vec::new(), HashSet::new(), None);
        loop {
            let page = youtube.subscriptions(who, next.as_deref()).await?;
            let before = channels.len();
            let found = page.channels.iter().filter_map(|found| Self::new(&found.id, &found.name));
            channels.extend(found.filter(|channel| known.insert(channel.id.clone())));
            next = page.next;
            // A page without anything new that still points to another one would load forever.
            if next.is_none() || channels.len() == before || channels.len() >= MAX_CHANNELS {
                return Ok(channels);
            }
        }
    }
}

pub fn is_channel_id(text: &str) -> bool {
    text.len() == ID_LENGTH
        && text.starts_with("UC")
        && text.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}
