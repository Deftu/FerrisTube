use anyhow::{Context, Result, anyhow};
use ferristube_account::Identity;
use serde_json::{Value, json};

use crate::api::YouTube;
use crate::edit::EditFailure;
use crate::flag::ReportForm;
use crate::json::{array, find, text};
use crate::live_chat::event::ChatEvent;
use crate::menu::{MenuItem, Question, menu_items};

// What YouTube does for the entries of the menu, and the names it has for that.
const DEEDS: [(&str, &str); 3] = [
    ("moderateLiveChatEndpoint", "live_chat/moderate"),
    ("liveChatActionEndpoint", "live_chat/live_chat_action"),
    ("manageLiveChatUserEndpoint", "live_chat/manage_user"),
];

// Leads to what this person may do with a message.
#[derive(Clone, Debug, PartialEq)]
pub struct ChatMenuLink {
    params: String,
}

#[derive(Clone, Debug)]
pub struct ChatMenuEntry {
    // In YouTube's words, like "Report" or "Block".
    pub label: String,
    // The name YouTube has for it, like "FLAG".
    pub icon: String,
    // To ask before it's done.
    pub question: Option<Question>,
    pub deed: ChatDeed,
}

#[derive(Clone, Debug)]
pub enum ChatDeed {
    Report(ReportForm),
    // For `YouTube::act_in_chat`.
    Act(ChatAction),
}

#[derive(Clone, Debug)]
pub struct ChatAction {
    endpoint: &'static str,
    params: String,
}

impl ChatMenuLink {
    pub(super) fn read(item: &Value) -> Option<Self> {
        let params = item["contextMenuEndpoint"]["liveChatItemContextMenuEndpoint"]["params"].as_str()?;
        Some(Self { params: params.to_owned() })
    }
}

impl ChatMenuEntry {
    // Nothing for what this app can't do.
    fn read(item: MenuItem) -> Option<Self> {
        let deed = match ReportForm::of_command(item.command) {
            Some(form) => ChatDeed::Report(form),
            None => ChatDeed::Act(DEEDS.iter().find_map(|(name, endpoint)| {
                let params = find(item.command, name)?["params"].as_str()?.to_owned();
                Some(ChatAction { endpoint, params })
            })?),
        };
        // It asks even if the question came in a shape that can't be read.
        let plain = || {
            find(item.command, "confirmDialogRenderer")?;
            Some(Question { title: item.label.clone(), lines: Vec::new(), answer: item.label.clone() })
        };
        let question = Question::read(item.command).or_else(plain);
        Some(Self { icon: item.icon.to_owned(), question, deed, label: item.label })
    }
}

impl YouTube {
    pub async fn chat_menu(&self, who: &Identity, link: &ChatMenuLink) -> Result<Vec<ChatMenuEntry>> {
        let answer = self.edit(who, "live_chat/get_item_context_menu", json!({"params": link.params})).await;
        let answer = answer.map_err(|failure| anyhow!("loading the menu of a chat message: {failure}"))?;
        let menu = find(&answer, "liveChatItemContextMenuSupportedRenderers").context("YouTube sent no menu")?;
        Ok(menu_items(menu).into_iter().filter_map(ChatMenuEntry::read).collect())
    }

    // Returns what it changes in the chat.
    pub async fn act_in_chat(&self, who: &Identity, action: &ChatAction) -> Result<Vec<ChatEvent>, EditFailure> {
        let answer = self.edit(who, action.endpoint, json!({"params": action.params})).await?;
        if answer["success"] == false || answer["errorMessage"].is_object() {
            let reason = find(&answer["errorMessage"], "errorText").and_then(text);
            return Err(EditFailure::Refused(anyhow!(reason.unwrap_or_else(|| "YouTube didn't do it".to_owned()))));
        }
        Ok(array(&answer["actions"]).iter().filter_map(ChatEvent::read).collect())
    }
}
