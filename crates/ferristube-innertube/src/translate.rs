use std::sync::Arc;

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
    // The names and the pictures of the emojis in the text, as a translation comes without them.
    emojis: Arc<[(String, String)]>,
}

impl TranslateOffer {
    pub(crate) fn of_comment(comment: &Value, content: &RichText, strings: &Value) -> Option<Self> {
        if comment["isTranslationAvailable"] == false {
            return None;
        }
        Self::read(&comment["translateData"], content, strings)
    }

    pub(crate) fn of_post(post: &Value, content: &RichText) -> Option<Self> {
        let offers = [&post["translateData"], &post["translateButton"]];
        offers.into_iter().find_map(|offer| Self::read(offer, content, &Value::Null))
    }

    fn read(offer: &Value, content: &RichText, strings: &Value) -> Option<Self> {
        let action = find(offer, "performCommentActionEndpoint")?["action"].as_str()?;
        let label = text(&offer["text"]).or_else(|| find(offer, "text").and_then(text));
        Some(Self {
            label: label.filter(|label| !label.trim().is_empty()).unwrap_or_else(|| "Translate".to_owned()),
            original: text(&strings["seeOriginalText"]).filter(|label| !label.is_empty()),
            action: action.to_owned(),
            emojis: content
                .emojis
                .iter()
                .filter_map(|emoji| Some((content.text.get(emoji.range.clone())?.to_owned(), emoji.picture.clone())))
                .collect(),
        })
    }
}

impl YouTube {
    // Changes nothing on YouTube, so nobody has to be signed in.
    pub async fn translate(&self, offer: &TranslateOffer) -> Result<RichText> {
        let body = json!({"actions": [offer.action]});
        let response = self.web("comment/perform_comment_action", body).await.context("translating a comment")?;
        let translated = find(&response, "translatedContent").map(RichText::read);
        let translated = translated.filter(|text| !text.text.trim().is_empty());
        let translated = translated.context("YouTube sent no translation")?;
        if !translated.emojis.is_empty() || offer.emojis.is_empty() {
            return Ok(translated);
        }
        let picture = |name: &str| offer.emojis.iter().find(|(known, _)| known == name).map(|(_, it)| it.clone());
        Ok(translated.with_pictures(picture))
    }
}
