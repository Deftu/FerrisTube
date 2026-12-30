use anyhow::anyhow;
use ferristube_account::Identity;
use serde_json::{Value, json};

use crate::api::YouTube;
use crate::edit::EditFailure;
use crate::history::FeedbackToken;
use crate::json::{find, find_all, text};
use crate::menu::menu_items;

// Something a card's menu offers against more like it.
#[derive(Clone, Debug)]
pub struct Dismissal {
    pub kind: DismissalKind,
    pub label: String,
    // What the card says once it's gone.
    pub done: Option<String>,
    pub token: FeedbackToken,
    pub undo: Option<Undo>,
    pub reasons: Option<Reasons>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DismissalKind {
    Video,
    Channel,
}

#[derive(Clone, Debug)]
pub struct Undo {
    pub label: String,
    pub token: FeedbackToken,
}

// What YouTube asks after a video is gone.
#[derive(Clone, Debug)]
pub struct Reasons {
    // Of the button that leads there.
    pub label: String,
    pub title: String,
    pub options: Vec<Reason>,
    pub send: Option<String>,
    pub cancel: Option<String>,
    // What to say after sending them.
    pub done: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Reason {
    pub label: String,
    pub token: FeedbackToken,
}

impl YouTube {
    // `tokens` come from one `Dismissal`. The questions are for when YouTube only sends them now.
    pub async fn send_feedback(
        &self,
        who: &Identity,
        tokens: &[FeedbackToken],
    ) -> Result<Option<Reasons>, EditFailure> {
        let tokens: Vec<_> = tokens.iter().map(FeedbackToken::as_str).collect();
        let body = json!({"feedbackTokens": tokens, "isFeedbackTokenUnencrypted": false, "shouldMerge": false});
        let response = self.edit(who, "feedback", body).await?;
        let answers = response["feedbackResponses"].as_array().map_or(&[][..], Vec::as_slice);
        if answers.iter().any(|answer| answer["isProcessed"] == false) {
            return Err(EditFailure::Refused(anyhow!("YouTube didn't take the feedback")));
        }
        if answers.is_empty() {
            return Err(EditFailure::Unclear(anyhow!("YouTube didn't say whether it took the feedback")));
        }
        Ok(Reasons::read(&response["feedbackResponses"], None))
    }
}

impl Dismissal {
    // `menu` is the card's ⋮ button, with its menu inside.
    pub(crate) fn read_all(menu: &Value) -> Vec<Self> {
        let mut found: Vec<Self> = Vec::new();
        for item in menu_items(menu) {
            let kind = match item.icon {
                "HIDE" | "NOT_INTERESTED" => DismissalKind::Video,
                "REMOVE" | "BLOCK_CHANNEL" => DismissalKind::Channel,
                _ => continue,
            };
            let Some(feedback) = find(item.command, "feedbackEndpoint") else { continue };
            let Some(token) = FeedbackToken::read(&feedback["feedbackToken"]) else { continue };
            if found.iter().any(|other| other.kind == kind) {
                continue;
            }
            let after = find(&feedback["actions"], "notificationMultiActionRenderer").unwrap_or(&feedback["actions"]);
            found.push(Self {
                kind,
                label: item.label,
                done: find(after, "responseText").and_then(text),
                token,
                undo: Undo::read(after),
                reasons: button_with(after, "dismissalFollowUpRenderer")
                    .and_then(|button| Reasons::read(button, text(&button["text"]))),
            });
        }
        found
    }
}

impl Undo {
    fn read(after: &Value) -> Option<Self> {
        let button = button_with(after, "undoToken")?;
        let token = FeedbackToken::read(find(button, "undoToken")?)?;
        Some(Self { label: text(&button["text"]).unwrap_or_else(|| "Undo".into()), token })
    }
}

impl Reasons {
    fn read(value: &Value, label: Option<String>) -> Option<Self> {
        let dialog = find(value, "dismissalFollowUpRenderer")?;
        let mut reasons = Vec::new();
        find_all(dialog, "dismissalReasonTextRenderer", &mut reasons);
        let options: Vec<_> = reasons.into_iter().filter_map(Reason::read).collect();
        let button = |name: &str| text(&find(&dialog[name], "buttonRenderer")?["text"]);
        (!options.is_empty()).then(|| Self {
            label: label.unwrap_or_else(|| "Tell us why".into()),
            title: text(&dialog["dismissalReasonsPrompt"]).unwrap_or_else(|| "Tell us why".into()),
            options,
            send: button("submitButton"),
            cancel: button("cancelButton"),
            done: find(dialog, "responseText").and_then(text),
        })
    }
}

impl Reason {
    fn read(reason: &Value) -> Option<Self> {
        Some(Self {
            label: [&reason["reason"], &reason["text"], &reason["title"]].into_iter().find_map(text)?,
            token: FeedbackToken::read(find(reason, "feedbackToken")?)?,
        })
    }
}

fn button_with<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
    let mut buttons = Vec::new();
    find_all(value, "buttonRenderer", &mut buttons);
    buttons.into_iter().find(|button| find(button, key).is_some())
}
