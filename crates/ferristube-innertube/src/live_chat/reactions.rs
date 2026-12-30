use serde_json::Value;

use crate::json::{array, number};

// More would only be a wall of emojis.
const MOST_EACH: f64 = 100.0;

// How often people sent an emoji to the stream itself, without a message.
#[derive(Clone, Debug, PartialEq)]
pub struct ChatReaction {
    pub emoji: String,
    pub count: u32,
}

impl ChatReaction {
    // In the order they came. YouTube counts them by the second.
    pub(super) fn read_all(response: &Value) -> Vec<Self> {
        let changes = array(&response["frameworkUpdates"]["entityBatchUpdate"]["mutations"]).iter();
        let seconds = changes.flat_map(|change| {
            array(&change["payload"]["emojiFountainDataEntity"]["reactionBuckets"])
                .iter()
                .flat_map(|second| array(&second["reactionsData"]))
        });
        let read = |reaction: &Value| {
            let count = number(&reaction["reactionCount"]).unwrap_or(1.0).clamp(0.0, MOST_EACH) as u32;
            let emoji = reaction["unicodeEmojiId"].as_str().filter(|emoji| !emoji.is_empty() && count > 0)?;
            Some(Self { emoji: emoji.to_owned(), count })
        };
        seconds.filter_map(read).collect()
    }
}
