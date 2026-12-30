use std::collections::{HashMap, HashSet};

use ferristube_account::Identity;
use gpui::{ScrollStrategy, SharedString, Task, UniformListScrollHandle};

use super::channel::Channel;
use crate::cleanup_page::{ListName, grouped};

// The channels of a file that aren't subscribed to yet, and what became of them.
pub struct Wanted {
    all: Vec<Channel>,
    // Lines of the file that weren't a channel on YouTube.
    pub left_out: usize,
    // Whose subscriptions they were compared with.
    pub who: Option<Identity>,
    pub load: Load,
    pub rows: Vec<Row>,
    // Places in `rows`.
    shown: Vec<usize>,
    words: Vec<String>,
    ticked: usize,
    // A place in `shown`.
    pub cursor: usize,
    pub scroll: UniformListScrollHandle,
    pub work: Option<Work>,
    // How it went the last time.
    pub report: SharedString,
    // The person wants to see the channels though Streamer mode covers them.
    pub is_uncovered: bool,
}

pub enum Load {
    Waiting,
    Running(#[expect(dead_code, reason = "dropping it stops the loading")] Task<()>),
    Failed,
    Done,
}

pub struct Row {
    pub id: String,
    pub name: SharedString,
    lowercase: String,
    pub is_ticked: bool,
    pub note: Option<Note>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Note {
    Refused,
    // The answer got lost.
    Unsure,
    // YouTube said yes, but it isn't on the list.
    Missing,
}

impl Note {
    pub fn text(self) -> &'static str {
        match self {
            Self::Refused => "YouTube refused this one",
            Self::Unsure => "May be subscribed already",
            Self::Missing => "Not on your list yet",
        }
    }
}

pub struct Work {
    pub done: usize,
    pub total: usize,
    pub is_sending: bool,
    pub is_stopping: bool,
    pub _task: Task<()>,
}

impl Work {
    pub fn text(&self) -> SharedString {
        if self.is_stopping {
            return "Stopping…".into();
        }
        format!("Subscribing: {} of {} done", grouped(self.done), grouped(self.total)).into()
    }
}

impl Wanted {
    pub fn new(all: Vec<Channel>, left_out: usize) -> Self {
        Self {
            all,
            left_out,
            who: None,
            load: Load::Waiting,
            rows: Vec::new(),
            shown: Vec::new(),
            words: Vec::new(),
            ticked: 0,
            cursor: 0,
            scroll: UniformListScrollHandle::new(),
            work: None,
            report: SharedString::default(),
            is_uncovered: false,
        }
    }

    pub fn count(&self) -> usize {
        self.all.len()
    }

    // Nothing is left to do or to say.
    pub fn is_over(&self) -> bool {
        self.work.is_none() && matches!(self.load, Load::Done) && self.rows.is_empty()
    }

    // For when it's someone else's turn, or nothing was compared yet.
    pub fn start_over(&mut self, who: Identity) {
        if self.who.as_ref() != Some(&who) {
            self.rows.clear();
            self.report = SharedString::default();
            self.arrange();
        }
        self.who = Some(who);
    }

    // Everything is ticked at first. Later, what was there before keeps its tick, and what comes back doesn't
    // go out again by itself.
    pub fn compare(&mut self, subscribed: &[Channel], is_first: bool) {
        let subscribed: HashSet<&str> = subscribed.iter().map(|channel| channel.id.as_str()).collect();
        let known: HashMap<_, _> = self
            .rows
            .drain(..)
            .map(|row| (row.id, (row.is_ticked, row.note.filter(|note| *note != Note::Unsure))))
            .collect();
        let missing = self.all.iter().filter(|channel| !subscribed.contains(channel.id.as_str()));
        self.rows = missing
            .map(|channel| {
                let new = if is_first { (true, None) } else { (false, Some(Note::Missing)) };
                let (is_ticked, note) = known.get(&channel.id).copied().unwrap_or(new);
                Row {
                    id: channel.id.clone(),
                    name: channel.name.clone().into(),
                    lowercase: channel.name.to_lowercase(),
                    is_ticked,
                    note,
                }
            })
            .collect();
        self.rows.sort_by(|one, another| one.lowercase.cmp(&another.lowercase));
        self.load = Load::Done;
        self.arrange();
    }

    pub fn filter(&mut self, text: &str) {
        self.words = text.split_whitespace().map(str::to_lowercase).collect();
        self.cursor = 0;
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        self.arrange();
    }

    fn arrange(&mut self) {
        let matches = |row: &Row| self.words.iter().all(|word| row.lowercase.contains(word));
        self.shown = (0..self.rows.len()).filter(|place| matches(&self.rows[*place])).collect();
        self.cursor = self.cursor.min(self.shown.len().saturating_sub(1));
        self.count_ticked();
    }

    fn count_ticked(&mut self) {
        self.ticked = self.rows.iter().filter(|row| row.is_ticked).count();
    }

    pub fn ticked(&self) -> usize {
        self.ticked
    }

    pub fn shown(&self) -> usize {
        self.shown.len()
    }

    pub fn get(&self, at: usize) -> Option<&Row> {
        self.rows.get(*self.shown.get(at)?)
    }

    pub fn toggle(&mut self, at: usize) {
        if let Some(row) = self.shown.get(at).and_then(|place| self.rows.get_mut(*place)) {
            row.is_ticked = !row.is_ticked;
            self.cursor = at;
            self.count_ticked();
        }
    }

    pub fn are_shown_ticked(&self) -> bool {
        self.shown.iter().all(|place| self.rows[*place].is_ticked)
    }

    // Only those that the filter shows.
    pub fn tick_shown(&mut self, is_ticked: bool) {
        for place in &self.shown {
            self.rows[*place].is_ticked = is_ticked;
        }
        self.count_ticked();
    }

    pub fn move_by(&mut self, step: isize) {
        self.cursor = self.cursor.saturating_add_signed(step).min(self.shown.len().saturating_sub(1));
        self.scroll.scroll_to_item(self.cursor, ScrollStrategy::Nearest);
    }

    pub fn remove(&mut self, id: &str) {
        self.rows.retain(|row| row.id != id);
        self.arrange();
    }

    pub fn mark(&mut self, id: &str, note: Note) {
        if let Some(row) = self.rows.iter_mut().find(|row| row.id == id) {
            row.note = Some(note);
            row.is_ticked = false;
        }
        self.count_ticked();
    }

    pub fn count_of(&self, note: Note) -> usize {
        self.rows.iter().filter(|row| row.note == Some(note)).count()
    }

    pub fn state(&self) -> SharedString {
        match (&self.work, &self.load) {
            (Some(work), _) => work.text(),
            (None, _) if !self.report.is_empty() => self.report.clone(),
            (None, Load::Done) => {
                format!("{} left to subscribe to", ListName::Subscriptions.count(self.rows.len())).into()
            }
            _ => format!("{} from a file", ListName::Subscriptions.count(self.count())).into(),
        }
    }
}
