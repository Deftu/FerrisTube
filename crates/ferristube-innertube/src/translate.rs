use anyhow::{Context, Result};
use serde_json::{Value, json};

use crate::api::YouTube;
use crate::json::{find, text};
use crate::rich_text::RichText;

// YouTube's offer to put a comment or a post into the person's language. Only there for another one.
#[derive(Clone, Debug)]
pub struct TranslateOffer {
    // Reads like "Translate to English".
    pub label: String,
    // Reads like "See original (Translated by Google)". For once it is translated.
    pub original: Option<String>,
    action: String,
}

impl TranslateOffer {
    pub(crate) fn of_comment(comment: &Value, strings: &Value) -> Option<Self> {
        if comment["isTranslationAvailable"] == false {
            return None;
        }
        Self::read(&comment["translateData"], strings)
    }

    pub(crate) fn of_post(post: &Value) -> Option<Self> {
        [&post["translateData"], &post["translateButton"]].into_iter().find_map(|offer| Self::read(offer, &Value::Null))
    }

    fn read(offer: &Value, strings: &Value) -> Option<Self> {
        let action = find(offer, "performCommentActionEndpoint")?["action"].as_str()?;
        let label = text(&offer["text"]).or_else(|| find(offer, "text").and_then(text));
        Some(Self {
            label: label.filter(|label| !label.trim().is_empty()).unwrap_or_else(|| "Translate".to_owned()),
            original: text(&strings["seeOriginalText"]).filter(|label| !label.is_empty()),
            action: action.to_owned(),
        })
    }
}

impl YouTube {
    // Changes nothing on YouTube, so nobody has to be signed in.
    pub async fn translate(&self, offer: &TranslateOffer) -> Result<RichText> {
        let body = json!({"actions": [offer.action]});
        let response = self.web("comment/perform_comment_action", body).await.context("translating a comment")?;
        let translated = find(&response, "translatedContent").map(RichText::read);
        translated.filter(|text| !text.text.trim().is_empty()).context("YouTube sent no translation")
    }
}
