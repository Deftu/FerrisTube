use std::ops::Range;
use std::sync::Arc;

use serde_json::Value;
use unicode_properties::{EmojiStatus, UnicodeEmoji};
use url::Url;

use crate::json::{array, image, number, text};
use crate::posts::PostLink;
use crate::shorts::ShortLink;

const PICTURE_WIDTH: u64 = 48;
// Asks for the colored shape of an emoji that is plain by default, like a heart.
const COLORED: char = '\u{fe0f}';

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RichText {
    pub text: Arc<str>,
    // Byte ranges of `text`, in order and never overlapping.
    pub links: Arc<[Link]>,
    // The same for the emojis that no font has, YouTube's own and those of a channel. A link can have some in it.
    pub emojis: Arc<[TextEmoji]>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TextEmoji {
    // The text has its name there, like ":face-blue-smiling:".
    pub range: Range<usize>,
    pub picture: String,
    // What a screen reader says.
    pub label: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    pub range: Range<usize>,
    pub target: Target,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    Web(String),
    // `start` is in seconds.
    Video { video_id: String, start: f64 },
    Short(ShortLink),
    Channel(String),
    Post(PostLink),
    Search(String),
}

impl RichText {
    pub(crate) fn read(value: &Value) -> Self {
        if let Some(content) = value["content"].as_str() {
            return from_content(content, array(&value["commandRuns"]), array(&value["attachmentRuns"]));
        }
        if let Some(runs) = value["runs"].as_array() {
            return from_runs(runs);
        }
        Self { text: text(value).unwrap_or_default().into(), ..Self::default() }
    }

    // Whether somebody wrote this, whatever was added to it for its emojis.
    pub(crate) fn is_written_as(&self, written: &str) -> bool {
        let letters = |text: &str| text.trim().chars().filter(|letter| *letter != COLORED).collect::<String>();
        letters(&self.text) == letters(written)
    }

    // For a text that came without pictures. `picture` knows the one for a name like ":face-blue-smiling:".
    pub fn with_pictures(mut self, picture: impl Fn(&str) -> Option<String>) -> Self {
        let mut emojis = Vec::new();
        let mut from = 0;
        while let Some(start) = self.text[from..].find(':').map(|at| from + at) {
            let Some(length) = self.text[start + 1..].find(':') else { break };
            let range = start..start + length + 2;
            from = start + 1;
            if let Some(picture) = picture(&self.text[range.clone()]) {
                from = range.end;
                emojis.push(TextEmoji { label: label_of(&self.text[range.clone()]), range, picture });
            }
        }
        self.emojis = emojis.into();
        self
    }
}

impl TextEmoji {
    fn read(range: Range<usize>, name: &str, pictures: &Value, label: &Value) -> Option<Self> {
        let label = label.as_str().map(|label| label.trim_matches(':')).filter(|label| !label.is_empty());
        Some(Self {
            range,
            picture: image(pictures, PICTURE_WIDTH).filter(|picture| picture.starts_with("http"))?,
            label: label.map_or_else(|| label_of(name), str::to_owned),
        })
    }
}

fn label_of(name: &str) -> String {
    name.trim_matches(':').to_owned()
}

// Other pictures also stand for some of the text, like the sign of a website in front of its address.
fn is_name(part: &str) -> bool {
    part.len() > 2 && part.starts_with(':') && part.ends_with(':') && !part.contains(char::is_whitespace)
}

// Without `COLORED` behind it, a font may have a plain shape for it.
fn is_plain(emoji: &str) -> bool {
    let mut characters = emoji.chars();
    let (Some(only), None) = (characters.next(), characters.next()) else { return false };
    matches!(only.emoji_status(), EmojiStatus::EmojiOther | EmojiStatus::EmojiModifierBase)
}

fn from_runs(runs: &[Value]) -> RichText {
    let mut text = String::new();
    let mut links = Vec::new();
    let mut emojis = Vec::new();
    for run in runs {
        let emoji = &run["emoji"];
        let is_own = emoji["isCustomEmoji"] == true;
        let shown = if is_own { &emoji["shortcuts"][0] } else { &emoji["emojiId"] };
        let part = run["text"].as_str().or_else(|| shown.as_str()).or_else(|| emoji["shortcuts"][0].as_str());
        let Some(part) = part.filter(|part| !part.is_empty()) else { continue };
        let start = text.len();
        text.push_str(part);
        if is_own {
            let label = &emoji["image"]["accessibility"]["accessibilityData"]["label"];
            emojis.extend(TextEmoji::read(start..text.len(), part, &emoji["image"], label));
        } else if emoji.is_object() && is_plain(part) {
            text.push(COLORED);
        }
        if let Some(target) = target(&run["navigationEndpoint"], part) {
            links.push(Link { range: start..text.len(), target });
        }
    }
    RichText { text: text.into(), links: links.into(), emojis: emojis.into() }
}

fn from_content(content: &str, commands: &[Value], attachments: &[Value]) -> RichText {
    if commands.is_empty() && attachments.is_empty() {
        return RichText { text: content.into(), ..RichText::default() };
    }
    // YouTube counts in UTF-16 units. The second half of a surrogate pair has no byte offset.
    let mut offsets = Vec::with_capacity(content.len() + 1);
    for (offset, character) in content.char_indices() {
        offsets.push(Some(offset));
        if character.len_utf16() == 2 {
            offsets.push(None);
        }
    }
    offsets.push(Some(content.len()));
    let offset = |units: u64| offsets.get(usize::try_from(units).ok()?).copied().flatten();
    let part = |run: &Value| {
        let first = run["startIndex"].as_u64()?;
        let range = offset(first)?..offset(first.checked_add(run["length"].as_u64()?)?)?;
        let part = content.get(range.clone()).filter(|part| !part.is_empty())?;
        Some((range, part))
    };

    let links = commands.iter().filter_map(|run| {
        let (range, label) = part(run)?;
        Some(Link { target: target(&run["onTap"]["innertubeCommand"], label)?, range })
    });
    let mut links = in_order(links.collect(), |link| &link.range);
    let mut emojis = Vec::new();
    let mut plain = Vec::new();
    for run in attachments {
        let Some((range, name)) = part(run) else { continue };
        let element = &run["element"];
        if is_name(name) {
            let (pictures, said) = (&element["type"]["imageType"]["image"], &element["properties"]);
            emojis.extend(TextEmoji::read(range, name, pictures, &said["accessibilityProperties"]["label"]));
        } else if is_plain(name) && !content[range.end..].starts_with(['\u{fe0e}', COLORED]) {
            plain.push(range.end);
        }
    }
    let mut emojis = in_order(emojis, |emoji| &emoji.range);
    if plain.is_empty() {
        return RichText { text: content.into(), links: links.into(), emojis: emojis.into() };
    }

    plain.sort_unstable();
    plain.dedup();
    let mut text = String::with_capacity(content.len() + plain.len() * COLORED.len_utf8());
    let mut from = 0;
    for &end in &plain {
        text.push_str(&content[from..end]);
        text.push(COLORED);
        from = end;
    }
    text.push_str(&content[from..]);
    let moved = |at: usize| at + plain.partition_point(|end| *end <= at) * COLORED.len_utf8();
    for range in links.iter_mut().map(|link| &mut link.range).chain(emojis.iter_mut().map(|emoji| &mut emoji.range)) {
        *range = moved(range.start)..moved(range.end);
    }
    RichText { text: text.into(), links: links.into(), emojis: emojis.into() }
}

// Sorts them, and drops what overlaps an earlier one.
fn in_order<T>(mut items: Vec<T>, range: impl Fn(&T) -> &Range<usize>) -> Vec<T> {
    items.sort_by_key(|item| range(item).start);
    let mut end = 0;
    items.retain(|item| {
        let range = range(item);
        let is_free = range.start >= end;
        if is_free {
            end = range.end;
        }
        is_free
    });
    items
}

pub(crate) fn target(command: &Value, label: &str) -> Option<Target> {
    if let Some(short) = ShortLink::read(&command["reelWatchEndpoint"]) {
        return Some(Target::Short(short));
    }
    let endpoint = &command["watchEndpoint"];
    if let Some(video_id) = endpoint["videoId"].as_str() {
        let start = number(&endpoint["startTimeSeconds"]).filter(|start| start.is_finite()).unwrap_or(0.0).max(0.0);
        return Some(Target::Video { video_id: video_id.to_owned(), start });
    }
    if let Some(post) = PostLink::read(command) {
        return Some(Target::Post(post));
    }
    match command["browseEndpoint"]["browseId"].as_str() {
        Some(id) if id.starts_with("UC") => return Some(Target::Channel(id.to_owned())),
        _ => {}
    }
    let url = command["urlEndpoint"]["url"]
        .as_str()
        .or_else(|| command["commandMetadata"]["webCommandMetadata"]["url"].as_str());
    if url.is_none() && command["browseEndpoint"]["browseId"] == "FEhashtag" {
        return Some(Target::Search(label.trim().to_owned()));
    }
    web_address(url?).map(Target::Web)
}

fn web_address(url: &str) -> Option<String> {
    let mut url = Url::parse("https://www.youtube.com").ok()?.join(url).ok()?;
    if matches!(url.host_str(), Some("www.youtube.com" | "youtube.com")) && url.path() == "/redirect" {
        let (_, address) = url.query_pairs().find(|(name, _)| name == "q")?;
        url = Url::parse(&address).ok()?;
    }
    matches!(url.scheme(), "http" | "https").then(|| url.into())
}
