use serde_json::Value;

use crate::json::{array, find, image, number, text};

const PICTURE_WIDTH: u64 = 88;

#[derive(Clone, Debug, PartialEq)]
pub struct ChatPoll {
    pub id: String,
    pub question: Option<String>,
    // Reads like "Some Channel • 1 min. ago • 1,234 votes".
    pub detail: Option<String>,
    pub picture: Option<String>,
    pub choices: Vec<ChatChoice>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ChatChoice {
    pub text: String,
    // From 0 to 1. Nothing until YouTube shows the votes.
    pub share: Option<f64>,
    // Reads like "47%".
    pub percentage: Option<String>,
    pub is_selected: bool,
}

impl ChatPoll {
    pub(super) fn read(value: &Value) -> Option<Self> {
        let poll = find(value, "pollRenderer")?;
        let header = &poll["header"]["pollHeaderRenderer"];
        let choices = array(&poll["choices"]).iter().filter_map(|choice| {
            Some(ChatChoice {
                text: text(&choice["text"])?,
                share: number(&choice["voteRatio"]),
                percentage: text(&choice["votePercentage"]),
                is_selected: choice["selected"] == true,
            })
        });
        Some(Self {
            id: poll["liveChatPollId"].as_str()?.to_owned(),
            question: text(&header["pollQuestion"]).filter(|question| !question.is_empty()),
            detail: text(&header["metadataText"]),
            picture: image(&header["thumbnail"], PICTURE_WIDTH),
            choices: choices.collect(),
        })
    }
}
