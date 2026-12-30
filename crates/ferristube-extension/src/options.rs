use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::info::{Info, Kind};

pub const MAX_ENTRIES: usize = 200;
// In characters.
pub const MAX_ENTRY_LENGTH: usize = 100;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Value {
    Switch(bool),
    Number(f64),
    // Also what was typed.
    Choice(String),
    List(Vec<Entry>),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    // As typed, or the id of a channel.
    pub text: String,
    // Only for a channel's id, which says nothing to the user.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Added {
    Yes,
    WasThere,
    // There are `MAX_ENTRIES` already.
    IsFull,
}

// Only what the user changed. Anything missing, or of the wrong kind, has its default.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Options(BTreeMap<String, Value>);

impl Options {
    pub fn set(&mut self, id: &str, value: Value) {
        self.0.insert(id.to_owned(), value);
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    // As they are saved, whatever their kind.
    pub fn values(&self) -> &BTreeMap<String, Value> {
        &self.0
    }

    pub fn remove_value(&mut self, id: &str) -> Option<Value> {
        self.0.remove(id)
    }

    pub fn is_on(&self, info: &Info, id: &str) -> bool {
        match (self.0.get(id), kind(info, id)) {
            (Some(Value::Switch(is_on)), Some(Kind::Switch { .. })) => *is_on,
            (_, Some(Kind::Switch { default })) => *default,
            _ => false,
        }
    }

    pub fn choice<'a>(&'a self, info: &Info, id: &str) -> &'a str {
        let Some(Kind::Choice { choices, default }) = kind(info, id) else { return "" };
        match self.0.get(id) {
            Some(Value::Choice(chosen)) if choices.iter().any(|choice| choice.id == chosen) => chosen,
            _ => default,
        }
    }

    // As it was typed, or nothing if it's too long.
    pub fn text<'a>(&'a self, info: &Info, id: &str) -> &'a str {
        match (self.0.get(id), kind(info, id)) {
            (Some(Value::Choice(text)), Some(Kind::Text { .. })) if text.chars().count() <= MAX_ENTRY_LENGTH => text,
            _ => "",
        }
    }

    pub fn number(&self, info: &Info, id: &str) -> f64 {
        let Some(Kind::Number { min, max, default, .. }) = kind(info, id) else { return 0.0 };
        match self.0.get(id) {
            Some(Value::Number(number)) if number.is_finite() => number.clamp(*min, *max),
            _ => *default,
        }
    }

    pub fn list(&self, info: &Info, id: &str) -> impl Iterator<Item = &Entry> {
        let entries = match (self.0.get(id), kind(info, id)) {
            (Some(Value::List(entries)), Some(Kind::List { .. })) => entries.as_slice(),
            _ => &[],
        };
        entries.iter().filter(|entry| entry.is_usable()).take(MAX_ENTRIES)
    }

    pub fn add(&mut self, info: &Info, id: &str, entry: Entry) -> Added {
        let mut entries: Vec<_> = self.list(info, id).cloned().collect();
        if entries.iter().any(|known| known.is_same(&entry)) {
            return Added::WasThere;
        }
        if entries.len() >= MAX_ENTRIES {
            return Added::IsFull;
        }
        entries.push(entry);
        self.set(id, Value::List(entries));
        Added::Yes
    }

    pub fn remove(&mut self, info: &Info, id: &str, entry: &Entry) {
        let entries = self.list(info, id).filter(|known| *known != entry).cloned().collect();
        self.set(id, Value::List(entries));
    }
}

impl Entry {
    fn is_usable(&self) -> bool {
        !self.text.trim().is_empty() && self.text.chars().count() <= MAX_ENTRY_LENGTH
    }

    // The case of an id matters, the case of words doesn't.
    fn is_same(&self, other: &Self) -> bool {
        match (&self.name, &other.name) {
            (Some(_), Some(_)) => self.text == other.text,
            (None, None) => self.text.to_lowercase() == other.text.to_lowercase(),
            _ => false,
        }
    }
}

fn kind(info: &Info, id: &str) -> Option<&'static Kind> {
    info.options.iter().find(|option| option.id == id).map(|option| &option.kind)
}
