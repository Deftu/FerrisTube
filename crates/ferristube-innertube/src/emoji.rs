use std::collections::HashMap;

use serde_json::Value;

use crate::json::{array, find, image, text};
use crate::live_chat::ChatEmoji;

const PICTURE_WIDTH: u64 = 48;
// Whose emoji everyone can use everywhere.
const YOUTUBE: &str = "UCkszU2WH9gy1mb0dV-11UJg";

// What can be put into a comment, in YouTube's groups.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EmojiSet {
    pub groups: Vec<EmojiGroup>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EmojiGroup {
    pub name: String,
    pub kind: EmojiGroupKind,
    pub emojis: Vec<Emoji>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EmojiGroupKind {
    YouTube,
    // The channel's own.
    Channel,
    People,
    Nature,
    Food,
    Travel,
    Activities,
    Objects,
    Symbols,
    Other,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Emoji {
    // What goes into the text: the emoji itself, or a name like ":face-blue-smiling:".
    pub text: String,
    // Nothing for the standard ones.
    pub picture: Option<String>,
    // A member's emoji that this person can't use.
    pub is_locked: bool,
}

impl EmojiSet {
    // The picture for a name in a text, for YouTube's own emojis and the channel's.
    pub fn picture(&self, name: &str) -> Option<String> {
        let emojis = self.groups.iter().flat_map(|group| &group.emojis);
        emojis.filter(|emoji| emoji.text == name).find_map(|emoji| emoji.picture.clone())
    }

    // For a live chat, which sends one list of the emoji that aren't standard ones.
    pub fn of_chat(emojis: &[ChatEmoji]) -> Self {
        let group = |name: &str, kind| {
            let is_youtube = kind == EmojiGroupKind::YouTube;
            let own = emojis.iter().filter(|emoji| emoji.is_custom && emoji.id.starts_with(YOUTUBE) == is_youtube);
            let emojis: Vec<_> = own
                .filter_map(|emoji| {
                    let (text, picture) = (emoji.shortcuts.first()?.clone(), Some(emoji.picture.clone()?));
                    Some(Emoji { text, picture, is_locked: emoji.is_locked })
                })
                .collect();
            (!emojis.is_empty()).then(|| EmojiGroup { name: name.to_owned(), kind, emojis })
        };
        let groups = [group("This channel", EmojiGroupKind::Channel), group("YouTube", EmojiGroupKind::YouTube)];
        Self { groups: groups.into_iter().flatten().collect() }
    }

    pub(crate) fn read(header: &Value) -> Self {
        let own: HashMap<_, _> = array(&header["customEmojis"])
            .iter()
            .filter_map(|emoji| Some((emoji["emojiId"].as_str()?, Emoji::read(emoji)?)))
            .collect();
        let picker = find(header, "emojiPickerRenderer").unwrap_or(&Value::Null);
        let groups = array(&picker["categories"]).iter().filter_map(|category| {
            let category = &category["emojiPickerCategoryRenderer"];
            let ids = array(&category["emojiIds"]).iter().filter_map(Value::as_str);
            // Without its picture, an own emoji would only be a number.
            let emojis: Vec<_> = ids
                .filter_map(|id| match own.get(id) {
                    Some(emoji) => Some(emoji.clone()),
                    None if id.contains('/') => None,
                    None => Some(Emoji { text: id.to_owned(), picture: None, is_locked: false }),
                })
                .collect();
            let kind = EmojiGroupKind::read(category);
            (!emojis.is_empty()).then(|| Some(EmojiGroup { name: text(&category["title"])?, kind, emojis }))?
        });
        Self { groups: groups.collect() }
    }
}

impl Emoji {
    fn read(emoji: &Value) -> Option<Self> {
        Some(Self {
            text: array(&emoji["shortcuts"]).first()?.as_str()?.to_owned(),
            picture: Some(image(&emoji["image"], PICTURE_WIDTH)?),
            is_locked: emoji["isLocked"] == true,
        })
    }
}

impl EmojiGroupKind {
    fn read(category: &Value) -> Self {
        match (category["categoryType"].as_str(), category["categoryId"].as_str()) {
            (Some("CATEGORY_TYPE_GLOBAL"), _) => Self::YouTube,
            (_, Some("people")) => Self::People,
            (_, Some("nature")) => Self::Nature,
            (_, Some("food")) => Self::Food,
            (_, Some("travel")) => Self::Travel,
            (_, Some("activities")) => Self::Activities,
            (_, Some("objects")) => Self::Objects,
            (_, Some("symbols")) => Self::Symbols,
            (Some("CATEGORY_TYPE_CUSTOM"), _) => Self::Channel,
            (_, Some(id)) if id.starts_with("UC") => Self::Channel,
            _ => Self::Other,
        }
    }
}
