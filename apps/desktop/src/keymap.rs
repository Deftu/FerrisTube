use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, LazyLock, PoisonError, RwLock};

use gpui::Keystroke;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::key_press::{ADD, DIGITS, Held, KeyPress, SUBTRACT, is_digit, parts};
use crate::shortcuts::{Entry, Shortcut};

static ACTIVE: LazyLock<RwLock<Arc<Keymap>>> = LazyLock::new(RwLock::default);

// The keys of each action that has others than at first, by its id. An empty list is an action without a key.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "Value")]
pub struct SavedShortcuts(BTreeMap<String, Vec<String>>);

impl From<Value> for SavedShortcuts {
    fn from(value: Value) -> Self {
        let Value::Object(entries) = value else { return Self::default() };
        let entries = entries.into_iter().filter_map(|(id, keys)| {
            let Value::Array(keys) = keys else { return None };
            let had_keys = !keys.is_empty();
            let keys: Vec<_> = keys.into_iter().filter_map(|key| key.as_str().map(str::to_owned)).collect();
            (!keys.is_empty() || !had_keys).then_some((id, keys))
        });
        Self(entries.collect())
    }
}

impl SavedShortcuts {
    fn keys(&self, entry: &Entry) -> Option<Vec<KeyPress>> {
        let saved = self.0.get(entry.id).filter(|_| !entry.is_fixed())?;
        let mut keys = Vec::new();
        for press in saved.iter().filter_map(|text| KeyPress::parse(text)) {
            if entry.can_have(&press) && !keys.contains(&press) {
                keys.push(press);
            }
        }
        (!keys.is_empty() || saved.is_empty()).then_some(keys)
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }

    pub fn set(&mut self, entry: &Entry, keys: &[KeyPress]) {
        if keys == entry.usual_keys() {
            self.0.remove(entry.id);
        } else {
            self.0.insert(entry.id.to_owned(), keys.iter().map(KeyPress::saved).collect());
        }
    }
}

pub struct Binding {
    pub entry: &'static Entry,
    pub keys: Vec<KeyPress>,
}

// What each key does, built once from the settings.
pub struct Keymap {
    saved: SavedShortcuts,
    bindings: Vec<Binding>,
    pages: Lookup,
    shorts: Lookup,
    sphere: Lookup,
    play_fast: Lookup,
}

impl Default for Keymap {
    fn default() -> Self {
        Self::new(SavedShortcuts::default())
    }
}

impl Keymap {
    pub fn active() -> Arc<Self> {
        ACTIVE.read().unwrap_or_else(PoisonError::into_inner).clone()
    }

    pub fn follow(saved: &SavedShortcuts) {
        if Self::active().saved != *saved {
            *ACTIVE.write().unwrap_or_else(PoisonError::into_inner) = Arc::new(Self::new(saved.clone()));
        }
    }

    fn new(saved: SavedShortcuts) -> Self {
        let wanted: Vec<_> = Entry::all().map(|entry| saved.keys(entry)).collect();
        let bindings = Entry::all().map(|entry| Binding { entry, keys: Vec::new() }).collect();
        let mut map = Self {
            saved,
            bindings,
            pages: Lookup::default(),
            shorts: Lookup::default(),
            sphere: Lookup::default(),
            play_fast: Lookup::default(),
        };
        // A key that the person chose for one action is no longer the usual key of another.
        for (index, entry) in Entry::all().enumerate() {
            map.fill(index, wanted[index].as_deref().unwrap_or_default());
            if entry.is_fixed() {
                map.fill(index, &entry.usual_keys());
            }
        }
        for (index, entry) in Entry::all().enumerate().filter(|(index, _)| wanted[*index].is_none()) {
            if !entry.is_fixed() {
                map.fill(index, &entry.usual_keys());
            }
        }
        for Binding { entry, keys } in &map.bindings {
            let lookup = match entry.shortcut {
                Shortcut::PlayFast => &mut map.play_fast,
                _ if entry.is_for_shorts() => &mut map.shorts,
                _ if entry.is_for_sphere() => &mut map.sphere,
                _ => &mut map.pages,
            };
            keys.iter().for_each(|press| lookup.add(press, entry.shortcut));
        }
        map
    }

    fn fill(&mut self, index: usize, keys: &[KeyPress]) {
        for press in keys {
            if self.users(self.bindings[index].entry, press).next().is_none() {
                self.bindings[index].keys.push(press.clone());
            }
        }
    }

    // What else has the key, where both could be meant.
    pub fn users(&self, entry: &Entry, press: &KeyPress) -> impl Iterator<Item = &Binding> {
        self.bindings.iter().filter(move |other| other.entry.is_used_with(entry) && other.keys.contains(press))
    }

    pub fn keys(&self, shortcut: Shortcut) -> &[KeyPress] {
        let binding = self.bindings.iter().find(|binding| binding.entry.shortcut == shortcut);
        binding.map_or(&[], |binding| &binding.keys)
    }

    pub fn find(&self, keystroke: &Keystroke) -> Option<Shortcut> {
        find(&[&self.pages, &self.play_fast], keystroke)
    }

    pub fn find_in_shorts(&self, keystroke: &Keystroke) -> Option<Shortcut> {
        find(&[&self.shorts, &self.pages], keystroke)
    }

    pub fn find_in_sphere(&self, keystroke: &Keystroke) -> Option<Shortcut> {
        find(&[&self.sphere, &self.pages, &self.play_fast], keystroke)
    }

    pub fn is_held_to_play_fast(&self, keystroke: &Keystroke) -> bool {
        find(&[&self.play_fast], keystroke).is_some()
    }
}

#[derive(Default)]
struct Lookup(HashMap<String, Vec<(Held, Shortcut)>>);

impl Lookup {
    fn add(&mut self, press: &KeyPress, shortcut: Shortcut) {
        self.0.entry(press.key.to_string()).or_default().push((press.held, shortcut));
    }

    fn get(&self, held: Held, key: &str) -> Option<Shortcut> {
        self.0.get(key)?.iter().find(|(needed, _)| *needed == held).map(|(_, shortcut)| *shortcut)
    }
}

fn find(lookups: &[&Lookup], keystroke: &Keystroke) -> Option<Shortcut> {
    let (held, key) = parts(keystroke)?;
    let get = |held, key| lookups.iter().find_map(|lookup| lookup.get(held, key));
    if let Some(shortcut) = get(held, key) {
        return Some(shortcut);
    }
    if is_digit(key) {
        return get(held, DIGITS);
    }
    // Without a use of their own, they are like the others with the same sign.
    match key {
        ADD => return get(held, "+"),
        SUBTRACT => return get(held, "-"),
        _ => {}
    }
    // Shift doesn't matter for a key that has no other use with it.
    held.shift.then(|| get(Held { shift: false, ..held }, key)).flatten()
}
