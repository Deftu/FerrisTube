mod chat_log;
mod event;
mod input;
mod item;
mod menu;
mod people;
mod poll;
mod reactions;

use std::collections::VecDeque;
use std::fmt::{Display, Formatter, Result as FmtResult};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, anyhow};
use ferristube_account::Identity;
use serde_json::{Value, json};
use tokio::time::{Instant, sleep_until};

use crate::api::YouTube;
use crate::edit::EditFailure;
use crate::json::{array, find, number, text};

pub use chat_log::{ChatEntry, ChatLog};
pub use event::{ChatEvent, ChatPin, ChatTicker};
pub use input::{ChatAnswer, ChatClosed, ChatForm, ChatInput};
pub use item::{
    ChatAuthor, ChatBadge, ChatBadgeKind, ChatColors, ChatEmoji, ChatItem, ChatItemKind, ChatPart, ChatText,
};
pub use menu::{ChatAction, ChatDeed, ChatMenuEntry, ChatMenuLink};
pub use people::ChatPeople;
pub use poll::{ChatChoice, ChatPoll};
pub use reactions::ChatReaction;

const FIRST_WAIT: Duration = Duration::from_secs(1);
// One answer only goes back about ten seconds, so a longer wait would lose messages.
const LONGEST_WAIT: Duration = Duration::from_secs(8);
const WAIT: Duration = Duration::from_secs(5);
const MAX_ATTEMPTS: u32 = 10;
const RETRY: Duration = Duration::from_secs(2);
const LONGEST_RETRY: Duration = Duration::from_secs(30);
// How much of a replay to have ready, in seconds.
const REPLAY_AHEAD: f64 = 10.0;
// A bigger jump between two calls is a seek.
const REPLAY_JUMP: f64 = 5.0;
const MOST_REPLAY: usize = 4000;

// What the video's page says about its chat.
#[derive(Clone, Debug)]
pub enum ChatOffer {
    Open(ChatLink),
    // Reads like "Chat is disabled for this live stream."
    Closed(String),
}

#[derive(Clone, Debug)]
pub struct ChatLink {
    token: String,
    pub is_replay: bool,
    reconnecting: Option<String>,
    disconnected: Option<String>,
}

// "Top chat" or "Live chat".
#[derive(Clone, Debug)]
pub struct ChatView {
    pub name: String,
    pub description: Option<String>,
    pub is_current: bool,
    token: String,
}

#[derive(Clone, Debug, Default)]
pub struct ChatBatch {
    pub events: Vec<ChatEvent>,
    // Only when YouTube sends them, which is at the start.
    pub views: Vec<ChatView>,
    pub input: Option<ChatInput>,
    pub emojis: Vec<ChatEmoji>,
    pub people: Option<ChatPeople>,
    pub reactions: Vec<ChatReaction>,
    // Until the next batch comes. The site shows the events one by one over this time.
    pub spread: Duration,
}

impl ChatOffer {
    // From a video's page. Nothing if the video never had a chat.
    pub(crate) fn read(response: &Value) -> Option<Self> {
        let bar = &response["contents"]["twoColumnWatchNextResults"]["conversationBar"];
        let chat = &bar["liveChatRenderer"];
        if let Some(token) = continuation(&chat["continuations"]) {
            let messages = &chat["clientMessages"];
            return Some(Self::Open(ChatLink {
                token: token.token,
                is_replay: chat["isReplay"] == true,
                reconnecting: text(&messages["reconnectMessage"]),
                disconnected: text(&messages["unableToReconnectMessage"]),
            }));
        }
        let reason = &bar["conversationBarRenderer"]["availabilityMessage"]["messageRenderer"]["text"];
        text(reason).map(Self::Closed)
    }
}

impl YouTube {
    pub async fn chat_offer(&self, video_id: &str) -> Result<Option<ChatOffer>> {
        let response = self.web("next", json!({"videoId": video_id})).await.context("loading the chat")?;
        Ok(ChatOffer::read(&response))
    }
}

// It was asked for again and again, without an answer.
#[derive(Debug)]
pub struct ChatGone {
    // In YouTube's words.
    pub reason: Option<String>,
}

impl Display for ChatGone {
    fn fmt(&self, f: &mut Formatter<'_>) -> FmtResult {
        f.write_str("the chat is gone")
    }
}

struct Continuation {
    token: String,
    wait: Option<Duration>,
    is_seek: bool,
}

// The first one that leads on.
fn continuation(continuations: &Value) -> Option<Continuation> {
    const KINDS: &[&str] = &[
        "invalidationContinuationData",
        "timedContinuationData",
        "liveChatReplayContinuationData",
        "reloadContinuationData",
    ];
    all_continuations(continuations, KINDS).next()
}

fn all_continuations<'a>(continuations: &'a Value, kinds: &'a [&str]) -> impl Iterator<Item = Continuation> + 'a {
    array(continuations).iter().filter_map(|continuation| {
        kinds.iter().find_map(|kind| {
            let data = &continuation[*kind];
            Some(Continuation {
                token: data["continuation"].as_str()?.to_owned(),
                wait: number(&data["timeoutMs"]).map(|wait| Duration::from_millis(wait.max(0.0) as u64)),
                is_seek: *kind == "playerSeekContinuationData",
            })
        })
    })
}

// The chat of one video. `ChatLog` turns its batches into what's on screen.
pub struct LiveChat {
    youtube: Arc<YouTube>,
    link: ChatLink,
    token: Option<String>,
    due: Instant,
    attempts: u32,
    has_to_clear: bool,
    // Of a replay: what comes next, by seconds of the video.
    replay: VecDeque<(f64, Vec<ChatEvent>)>,
    replayed: f64,
    seek_token: Option<String>,
    first_token: String,
}

impl LiveChat {
    pub fn new(youtube: Arc<YouTube>, link: &ChatLink) -> Self {
        Self {
            youtube,
            token: Some(link.token.clone()),
            first_token: link.token.clone(),
            link: link.clone(),
            due: Instant::now(),
            attempts: 0,
            has_to_clear: false,
            replay: VecDeque::new(),
            replayed: 0.0,
            seek_token: None,
        }
    }

    pub fn is_replay(&self) -> bool {
        self.link.is_replay
    }

    // The next batch starts from nothing.
    pub fn choose(&mut self, view: &ChatView) {
        self.first_token.clone_from(&view.token);
        self.restart(Some(view.token.clone()));
    }

    fn restart(&mut self, token: Option<String>) {
        self.token = token;
        self.has_to_clear = true;
        self.due = Instant::now();
        self.attempts = 0;
        self.replay.clear();
    }

    // Waits as long as YouTube asks, then returns what happened since. Nothing once the chat is over.
    // It's safe to drop the future and call this again.
    pub async fn next(&mut self) -> Result<Option<ChatBatch>> {
        sleep_until(self.due).await;
        let Some(token) = self.token.clone() else { return Ok(None) };
        let answer = self.youtube.web("live_chat/get_live_chat", json!({"continuation": token})).await;
        let response = match answer {
            Ok(response) => response,
            Err(error) => return self.retry(error).map(Some),
        };
        self.attempts = 0;
        let page = page(&response);
        let next = continuation(&page["continuations"]);
        let wait = next.as_ref().map_or(WAIT, |next| next.wait.unwrap_or(WAIT)).clamp(FIRST_WAIT, LONGEST_WAIT);
        self.token = next.map(|next| next.token);
        self.due = Instant::now() + wait;
        let reactions = ChatReaction::read_all(&response);
        let mut batch = ChatBatch { spread: wait, reactions, ..Self::read(page) };
        self.clear_first(&mut batch);
        Ok(Some(batch))
    }

    // What to show at `position`, in seconds of the video. Call it about once a second, and after a
    // seek. Going back starts the chat again from there.
    pub async fn replay(&mut self, position: f64) -> Result<ChatBatch> {
        let is_seek = position < self.replayed || position > self.replayed + REPLAY_JUMP;
        if is_seek {
            let token = self.seek_token.clone().unwrap_or_else(|| self.first_token.clone());
            self.restart(Some(token));
        }
        self.replayed = position;
        let mut batch = ChatBatch::default();
        let is_short = self.replay.back().is_none_or(|(at, _)| *at < position + REPLAY_AHEAD);
        if is_short && self.replay.len() < MOST_REPLAY && Instant::now() >= self.due {
            match self.load_replay(position).await {
                Ok(first) => batch = first,
                Err(error) => batch = self.retry(error)?,
            }
        }
        while let Some((_, events)) = self.replay.pop_front_if(|(at, _)| *at <= position) {
            batch.events.extend(events);
        }
        self.clear_first(&mut batch);
        Ok(batch)
    }

    async fn load_replay(&mut self, position: f64) -> Result<ChatBatch> {
        let Some(token) = self.token.clone() else { return Ok(ChatBatch::default()) };
        let offset = (position.max(0.0) * 1000.0) as u64;
        let body = json!({"continuation": token, "currentPlayerState": {"playerOffsetMs": offset.to_string()}});
        let response = self.youtube.web("live_chat/get_live_chat_replay", body).await?;
        self.attempts = 0;
        let page = page(&response);
        self.token = continuation(&page["continuations"]).map(|next| next.token);
        let seek = all_continuations(&page["continuations"], &["playerSeekContinuationData"]).find(|it| it.is_seek);
        self.seek_token = seek.map(|seek| seek.token).or(self.seek_token.take());
        self.due = Instant::now() + FIRST_WAIT;
        let batch = Self::read(page);
        for action in array(&page["actions"]) {
            let action = &action["replayChatItemAction"];
            let Some(at) = number(&action["videoOffsetTimeMsec"]) else { continue };
            let events: Vec<_> = array(&action["actions"]).iter().filter_map(ChatEvent::read).collect();
            self.replay.push_back((at / 1000.0, events));
        }
        Ok(batch)
    }

    fn read(page: &Value) -> ChatBatch {
        let emojis = array(&page["emojis"]).iter().filter_map(ChatEmoji::read).collect();
        ChatBatch {
            events: array(&page["actions"]).iter().filter_map(ChatEvent::read).collect(),
            views: ChatView::read_all(&page["header"]),
            input: ChatInput::read(&page["actionPanel"]),
            emojis,
            people: ChatPeople::read(&page["participantsList"]),
            reactions: Vec::new(),
            spread: Duration::ZERO,
        }
    }

    fn clear_first(&mut self, batch: &mut ChatBatch) {
        if self.has_to_clear {
            self.has_to_clear = false;
            batch.events.insert(0, ChatEvent::Cleared);
        }
    }

    fn retry(&mut self, error: anyhow::Error) -> Result<ChatBatch> {
        self.attempts += 1;
        if self.attempts >= MAX_ATTEMPTS {
            self.token = None;
            return Err(error.context(ChatGone { reason: self.link.disconnected.clone() }));
        }
        log::warn!("loading the chat (attempt {}): {error:#}", self.attempts);
        self.due = Instant::now() + (RETRY * self.attempts).min(LONGEST_RETRY);
        let events = match &self.link.reconnecting {
            Some(message) if self.attempts == 1 => vec![ChatEvent::Reconnecting(message.clone())],
            _ => Vec::new(),
        };
        Ok(ChatBatch { events, ..ChatBatch::default() })
    }

    pub async fn send(&self, who: &Identity, form: &ChatForm, message: &str) -> Result<ChatAnswer, EditFailure> {
        self.youtube.send_to_chat(who, form, message).await
    }
}

impl YouTube {
    // YouTube's answer has the message as others see it.
    pub async fn send_to_chat(
        &self,
        who: &Identity,
        form: &ChatForm,
        message: &str,
    ) -> Result<ChatAnswer, EditFailure> {
        if message.trim().is_empty() {
            return Err(EditFailure::Refused(anyhow!("the message is empty")));
        }
        let body = json!({
            "params": form.params(),
            "clientMessageId": form.next_id(),
            "richMessage": {"textSegments": [{"text": message}]},
        });
        let response = self.edit(who, "live_chat/send_message", body).await?;
        Ok(ChatAnswer::read(&response))
    }
}

// The first answer can have another shape than the ones after it.
fn page(response: &Value) -> &Value {
    let next = &response["continuationContents"]["liveChatContinuation"];
    if next.is_object() { next } else { &response["contents"]["liveChatRenderer"] }
}

impl ChatView {
    fn read_all(header: &Value) -> Vec<Self> {
        let Some(menu) = find(&header["liveChatHeaderRenderer"]["viewSelector"], "subMenuItems") else {
            return Vec::new();
        };
        let views = array(menu).iter().filter_map(|view| {
            Some(Self {
                name: text(&view["title"])?,
                description: text(&view["subtitle"]),
                is_current: view["selected"] == true,
                token: view["continuation"]["reloadContinuationData"]["continuation"].as_str()?.to_owned(),
            })
        });
        views.collect()
    }
}
