use std::collections::VecDeque;
use std::sync::Arc;

use crate::live_chat::event::{ChatEvent, ChatPin};
use crate::live_chat::item::ChatItem;
use crate::live_chat::poll::ChatPoll;

const KEPT: usize = 400;

// What a chat shows now. It keeps the newest few hundred items, however long the stream runs.
#[derive(Clone, Debug, Default)]
pub struct ChatLog {
    pub entries: VecDeque<ChatEntry>,
    pub pinned: Option<ChatPin>,
    pub poll: Option<ChatPoll>,
    // How many items had to go because newer ones came.
    pub dropped: u64,
    pub reconnecting: Option<String>,
}

#[derive(Clone, Debug)]
pub struct ChatEntry {
    pub item: Arc<ChatItem>,
    // What to show in its place, like "[message deleted]".
    pub deleted: Option<Arc<str>>,
}

impl ChatLog {
    // Tickers are up to the caller, because they go away with time.
    pub fn apply(&mut self, event: ChatEvent) {
        if !matches!(event, ChatEvent::Reconnecting(_)) {
            self.reconnecting = None;
        }
        match event {
            ChatEvent::Cleared => *self = Self { dropped: self.dropped, ..Self::default() },
            ChatEvent::Added(item) => self.add(*item),
            ChatEvent::Replaced { id, item: Some(item) } => match self.find(&id) {
                Some(entry) => entry.item = Arc::new(*item),
                None => self.add(*item),
            },
            ChatEvent::Replaced { id, item: None } | ChatEvent::Removed { id } => {
                self.entries.retain(|entry| entry.item.id != id);
            }
            ChatEvent::Deleted { id, notice } => {
                let notice = Arc::from(notice.unwrap_or_default());
                if let Some(entry) = self.find(&id) {
                    entry.deleted = Some(notice);
                }
            }
            ChatEvent::AuthorDeleted { channel_id, notice } => {
                let notice: Arc<str> = notice.unwrap_or_default().into();
                let entries = self.entries.iter_mut().filter(|entry| entry.is_by(&channel_id));
                entries.for_each(|entry| entry.deleted = Some(notice.clone()));
            }
            ChatEvent::AuthorRemoved { channel_id } => self.entries.retain(|entry| !entry.is_by(&channel_id)),
            ChatEvent::Pinned(pin) => self.pinned = Some(*pin),
            ChatEvent::Unpinned { id } => {
                self.pinned.take_if(|pin| pin.id == id);
            }
            ChatEvent::Poll(poll) => {
                // An update can leave out what the first one said.
                let question = self.poll.take().filter(|old| old.id == poll.id).and_then(|old| old.question);
                self.poll = Some(ChatPoll { question: poll.question.or(question), ..poll });
            }
            ChatEvent::PollClosed => self.poll = None,
            ChatEvent::Ticker(_) => {}
            ChatEvent::Reconnecting(message) => self.reconnecting = Some(message),
        }
    }

    fn find(&mut self, id: &str) -> Option<&mut ChatEntry> {
        self.entries.iter_mut().rev().find(|entry| &*entry.item.id == id)
    }

    fn add(&mut self, item: ChatItem) {
        // What this person sent comes twice.
        let is_same =
            |old: &ChatItem| old.id == item.id || (old.client_id.is_some() && old.client_id == item.client_id);
        if self.entries.iter().rev().any(|entry| is_same(&entry.item)) {
            return;
        }
        self.entries.push_back(ChatEntry { item: Arc::new(item), deleted: None });
        if self.entries.len() > KEPT {
            self.entries.pop_front();
            self.dropped += 1;
        }
    }
}

impl ChatEntry {
    fn is_by(&self, channel_id: &str) -> bool {
        self.item.author.as_ref().and_then(|author| author.channel_id.as_deref()) == Some(channel_id)
    }
}
