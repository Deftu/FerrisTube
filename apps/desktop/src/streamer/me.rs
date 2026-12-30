use std::sync::Arc;

use ferristube_innertube::{Link, RichText};
use ferristube_streamer::{find_handle, replace_handles};

use crate::accounts::Group;

pub const YOU: &str = "You";
const YOUR_HANDLE: &str = "@you";

// What tells the person's own accounts from others. All of them, because switching goes from one to another.
#[derive(Debug, Default, PartialEq)]
pub struct Me {
    channels: Vec<String>,
    handles: Vec<String>,
    names: Vec<String>,
}

impl Me {
    pub fn read(groups: &[Group]) -> Self {
        let entries = || groups.iter().flat_map(|group| &group.entries).filter(|entry| entry.key.is_some());
        let list = |texts: &mut dyn Iterator<Item = String>| {
            let mut texts: Vec<_> = texts.filter(|text| !text.is_empty()).collect();
            // The longest first, because one can begin like another.
            texts.sort_by_key(|text| usize::MAX - text.len());
            texts.dedup();
            texts
        };
        Self {
            channels: list(&mut entries().filter_map(|entry| entry.channel_id.as_ref()).map(ToString::to_string)),
            handles: list(
                &mut entries()
                    .filter_map(|entry| entry.handle.as_ref())
                    .map(|handle| if handle.starts_with('@') { handle.to_string() } else { format!("@{handle}") }),
            ),
            names: list(&mut entries().map(|entry| entry.name.to_string())),
        }
    }

    // By its ID or its handle.
    pub fn has_channel(&self, id: &str) -> bool {
        self.channels.iter().any(|channel| channel == id) || self.is_handle(id)
    }

    fn is_handle(&self, text: &str) -> bool {
        text.starts_with('@') && self.handles.iter().any(|handle| handle.eq_ignore_ascii_case(text))
    }

    pub fn has_name(&self, name: &str) -> bool {
        self.names.iter().any(|own| own == name) || self.is_handle(name)
    }

    pub fn is_in(&self, text: &str) -> bool {
        find_handle(text, &self.handles).is_some()
    }

    pub fn leave_out(&self, text: &str) -> Option<String> {
        replace_handles(text, &self.handles, YOUR_HANDLE)
    }

    pub fn leave_out_of(&self, rich: &RichText) -> Option<RichText> {
        let first = find_handle(&rich.text, &self.handles)?;
        // The links behind it move by as much as the text gets shorter.
        let mut text = rich.text[..first.start].to_owned();
        let mut links = rich.links.to_vec();
        let (mut read, mut found) = (first.start, Some(first));
        while let Some(range) = found {
            text.push_str(&rich.text[read..range.start]);
            let shift = |links: &mut Vec<Link>, at: usize, grown: isize| {
                for link in links {
                    let moved = |end: usize| end.checked_add_signed(grown).unwrap_or(end);
                    if link.range.start > at {
                        link.range.start = moved(link.range.start);
                    }
                    if link.range.end > at {
                        link.range.end = moved(link.range.end);
                    }
                }
            };
            shift(&mut links, text.len(), YOUR_HANDLE.len() as isize - range.len() as isize);
            text.push_str(YOUR_HANDLE);
            read = range.end;
            found = find_handle(&rich.text[read..], &self.handles).map(|next| next.start + read..next.end + read);
        }
        text.push_str(&rich.text[read..]);
        let is_right = |link: &Link| text.get(link.range.clone()).is_some_and(|part| !part.is_empty());
        links.retain(is_right);
        Some(RichText { text: text.into(), links: Arc::from(links) })
    }
}
