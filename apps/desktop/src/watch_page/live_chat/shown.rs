use std::collections::VecDeque;
use std::mem::take;

use ferristube_innertube::{ChatEvent, ChatLog};
use gpui::{FollowMode, ListAlignment, ListState, px};

use super::banners::{Pinned, Poll};
use super::paint::Paint;
use super::row::Row;
use super::tickers::Tickers;

const OVERDRAW: f32 = 200.0;
// Of what came while the person reads something further up.
const MOST_HELD: usize = 1000;

// The chat as it's drawn. It stands still while the person has scrolled up.
pub struct Shown {
    log: ChatLog,
    pub rows: VecDeque<Row>,
    pub list: ListState,
    held: VecDeque<ChatEvent>,
    pub pinned: Option<Pinned>,
    pub poll: Option<Poll>,
    pub tickers: Tickers,
}

impl Default for Shown {
    fn default() -> Self {
        let list = ListState::new(0, ListAlignment::Bottom, px(OVERDRAW));
        list.set_follow_mode(FollowMode::Tail);
        Self {
            log: ChatLog::default(),
            rows: VecDeque::new(),
            list,
            held: VecDeque::new(),
            pinned: None,
            poll: None,
            tickers: Tickers::default(),
        }
    }
}

impl Shown {
    pub fn is_held(&self) -> bool {
        !self.rows.is_empty() && !self.list.is_following_tail()
    }

    pub fn has_held(&self) -> bool {
        !self.held.is_empty()
    }

    pub fn reconnecting(&self) -> Option<&str> {
        self.log.reconnecting.as_deref()
    }

    pub fn show(&mut self, events: impl Iterator<Item = ChatEvent>, paint: &Paint) {
        let mut is_held = self.is_held();
        for event in events {
            if matches!(event, ChatEvent::Cleared) {
                is_held = false;
                self.held.clear();
                self.tickers.clear();
                self.list.set_follow_mode(FollowMode::Tail);
            } else if is_held {
                let is_new = matches!(event, ChatEvent::Added(_));
                if is_new {
                    self.held.push_back(event);
                } else {
                    // What was taken away mustn't stay, and mustn't come back with the held messages.
                    self.held.push_back(event.clone());
                    self.apply(event, paint);
                }
                if self.held.len() > MOST_HELD {
                    self.held.pop_front();
                }
                continue;
            }
            self.apply(event, paint);
        }
        self.sync(paint);
    }

    pub fn go_down(&mut self, paint: &Paint) {
        self.list.set_follow_mode(FollowMode::Tail);
        self.release(paint);
    }

    pub fn release(&mut self, paint: &Paint) {
        for event in take(&mut self.held) {
            if !matches!(event, ChatEvent::Ticker(_)) {
                self.apply(event, paint);
            }
        }
        self.sync(paint);
    }

    fn apply(&mut self, event: ChatEvent, paint: &Paint) {
        match event {
            ChatEvent::Ticker(ticker) => {
                self.tickers.add(*ticker, paint);
                return;
            }
            ChatEvent::Deleted { ref id, .. } | ChatEvent::Removed { ref id } => self.tickers.remove(id),
            ChatEvent::AuthorDeleted { ref channel_id, .. } | ChatEvent::AuthorRemoved { ref channel_id } => {
                self.tickers.remove_author(channel_id);
            }
            _ => {}
        }
        let has_banner = matches!(
            event,
            ChatEvent::Cleared
                | ChatEvent::Pinned(_)
                | ChatEvent::Unpinned { .. }
                | ChatEvent::Poll(_)
                | ChatEvent::PollClosed
        );
        self.log.apply(event);
        if has_banner {
            self.read_banners(paint);
        }
    }

    fn read_banners(&mut self, paint: &Paint) {
        let is_open = self.pinned.as_ref().is_some_and(|pinned| pinned.is_open);
        self.pinned = self.log.pinned.as_ref().map(|pin| Pinned::new(pin, paint));
        if let Some(pinned) = &mut self.pinned {
            pinned.is_open = is_open;
        }
        let is_open = self.poll.as_ref().is_none_or(|poll| poll.is_open);
        self.poll = self.log.poll.as_ref().map(Into::into);
        if let Some(poll) = &mut self.poll {
            poll.is_open = is_open;
        }
    }

    // For another theme, or when Streamer mode turns on or off.
    pub fn repaint(&mut self, paint: &Paint) {
        for (row, entry) in self.rows.iter_mut().zip(&self.log.entries) {
            *row = Row::new(entry, paint);
        }
        self.list.remeasure_items(0..self.rows.len());
        self.tickers.repaint(paint);
        self.read_banners(paint);
    }

    // Both are in the same order, so whatever doesn't match is gone from the log.
    fn sync(&mut self, paint: &Paint) {
        for (index, entry) in self.log.entries.iter().enumerate() {
            let gone = self.rows.iter().skip(index).take_while(|row| row.item.id != entry.item.id).count();
            if gone > 0 {
                self.rows.drain(index..index + gone);
                self.list.splice(index..index + gone, 0);
            }
            match self.rows.get_mut(index) {
                Some(row) if row.is_of(entry) => {}
                Some(row) => {
                    *row = Row::new(entry, paint);
                    self.list.remeasure_items(index..index + 1);
                }
                None => {
                    self.rows.push_back(Row::new(entry, paint));
                    self.list.splice(index..index, 1);
                }
            }
        }
        let count = self.log.entries.len();
        if self.rows.len() > count {
            self.list.splice(count..self.rows.len(), 0);
            self.rows.truncate(count);
        }
    }
}
