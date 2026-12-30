use ferristube_extension::{Entries, MAX_ENTRY_LENGTH};
use ferristube_innertube::{PageLink, page_link};

const CHANNEL_ID_LENGTH: usize = 24;

// What somebody typed to add to a list of an extension.
pub enum Typed {
    Entry(String),
    // An id, or what follows youtube.com/ in the address.
    Channel(String),
    Problem(&'static str),
}

impl Typed {
    pub fn read(text: &str, of: Entries) -> Self {
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        if of == Entries::Channels {
            match page_link(&text) {
                Some(PageLink::Channel(address)) => return Self::Channel(address),
                Some(_) => return Self::Problem("That link doesn't go to a channel."),
                None if is_link(&text) => return Self::Problem("That link doesn't go to a channel."),
                None if is_handle(&text) || is_channel_id(&text) => return Self::Channel(text),
                None => {}
            }
        }
        if text.chars().count() > MAX_ENTRY_LENGTH {
            return Self::Problem("That's too long. Keep it under 100 characters.");
        }
        Self::Entry(text)
    }
}

fn is_link(text: &str) -> bool {
    let text = text.to_ascii_lowercase();
    text.contains("://")
        || ["www.", "youtube.com", "m.youtube.com", "youtu.be"].iter().any(|start| text.starts_with(start))
}

fn is_handle(text: &str) -> bool {
    text.strip_prefix('@').is_some_and(|name| !name.is_empty() && !name.contains([' ', '/']))
}

fn is_channel_id(text: &str) -> bool {
    text.len() == CHANNEL_ID_LENGTH
        && text.starts_with("UC")
        && text.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}
