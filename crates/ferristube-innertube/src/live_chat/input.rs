use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use rand::random;
use serde_json::Value;

use crate::json::{array, find, image, number, text};
use crate::live_chat::event::ChatEvent;
use crate::live_chat::item::ChatItem;

const LONGEST: f64 = 200.0;
const AVATAR_WIDTH: u64 = 64;

// What's below the chat.
#[derive(Clone, Debug)]
pub enum ChatInput {
    Open(ChatForm),
    Closed(ChatClosed),
}

#[derive(Clone, Debug)]
pub struct ChatForm {
    pub name: Option<String>,
    pub avatar: Option<String>,
    // Reads like "Say something… (slow mode is on)".
    pub placeholder: Option<String>,
    // In characters. A custom emoji counts as `emoji_length`.
    pub longest: usize,
    pub emoji_length: usize,
    params: String,
    prefix: String,
    sent: Arc<AtomicU64>,
}

// Why this person can't write, in YouTube's words: signed out, for members or subscribers only.
#[derive(Clone, Debug)]
pub struct ChatClosed {
    pub reason: String,
    // The name YouTube has for it, like "SPONSORSHIPS".
    pub icon: Option<String>,
}

#[derive(Clone, Debug)]
pub enum ChatAnswer {
    // The events have the message itself. The chat brings it again, and `ChatLog` shows it once.
    Sent(Vec<ChatEvent>),
    Refused {
        // YouTube's reason, if it gave one.
        reason: Option<String>,
        // In slow mode: how long to wait, in seconds.
        wait: Option<f64>,
    },
}

impl ChatInput {
    pub(super) fn read(panel: &Value) -> Option<Self> {
        let form = &panel["liveChatMessageInputRenderer"];
        if let Some(form) = ChatForm::read(form) {
            return Some(Self::Open(form));
        }
        let (_, panel) = panel.as_object()?.iter().find(|(name, _)| name.ends_with("Renderer"))?;
        let reason = text(&panel["message"]).or_else(|| text(find(panel, "text")?))?;
        let icon = panel["icon"]["iconType"].as_str().map(str::to_owned);
        Some(Self::Closed(ChatClosed { reason, icon }))
    }
}

impl ChatForm {
    fn read(form: &Value) -> Option<Self> {
        let send = find(&form["sendButton"], "sendLiveChatMessageEndpoint")?;
        let field = &form["inputField"]["liveChatTextInputFieldRenderer"];
        let prefix = send["clientIdPrefix"].as_str().map_or_else(|| format!("{:016x}", random::<u64>()), str::to_owned);
        Some(Self {
            name: text(&form["authorName"]),
            avatar: image(&form["authorPhoto"], AVATAR_WIDTH),
            placeholder: text(&field["placeholder"]),
            longest: number(&field["maxCharacterLimit"]).unwrap_or(LONGEST) as usize,
            emoji_length: number(&field["emojiCharacterCount"]).unwrap_or(1.0) as usize,
            params: send["params"].as_str()?.to_owned(),
            prefix,
            sent: Arc::default(),
        })
    }

    pub(super) fn params(&self) -> &str {
        &self.params
    }

    // As YouTube counts it. `shortcuts` are those of the chat's own emojis.
    pub fn length(&self, text: &str, shortcuts: &[impl AsRef<str>]) -> usize {
        let mut length = text.chars().count();
        if text.contains(':') {
            for name in shortcuts {
                let name: &str = name.as_ref();
                let times = text.matches(name).count();
                length = (length + times * self.emoji_length).saturating_sub(times * name.chars().count());
            }
        }
        length
    }

    // Whether this is the last message that went out from here, as the chat brings it to everyone.
    pub fn is_last_sent(&self, item: &ChatItem) -> bool {
        let number = item.client_id.as_deref().and_then(|id| id.strip_prefix(&self.prefix)?.parse::<u64>().ok());
        number.is_some_and(|number| number + 1 == self.sent.load(Ordering::Relaxed))
    }

    pub(super) fn next_id(&self) -> String {
        format!("{}{}", self.prefix, self.sent.fetch_add(1, Ordering::Relaxed))
    }
}

impl ChatAnswer {
    pub(super) fn read(response: &Value) -> Self {
        let events: Vec<_> = array(&response["actions"]).iter().filter_map(ChatEvent::read).collect();
        let is_sent = events.iter().any(|event| matches!(event, ChatEvent::Added(_)));
        if is_sent {
            return Self::Sent(events);
        }
        let error = &response["errorMessage"];
        let reason = find(error, "errorText").and_then(text);
        let reason = reason.or_else(|| text(find(error, "text")?)).or_else(|| text(error));
        let wait = find(response, "timeoutDurationUsec").and_then(number).map(|wait| wait / 1e6);
        Self::Refused { reason, wait }
    }
}
