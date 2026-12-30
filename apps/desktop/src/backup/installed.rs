use std::mem::take;

use ferristube_extension::{Entry, Info, MAX_ENTRY_LENGTH};
use ferristube_wasm::{is_id, is_label};
use gpui::{App, SharedString};
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};

use super::kept::{MAX_ENTRY_NAME, Restored, any, read_options, restore_options};
use crate::settings::Settings;
use crate::user_extensions::{CardPlace, Preference, UserExtension, Waiting};

const HIDES: &str = "hides_on_video";
const INSTALLED: &str = "installed";
// Whoever made the file decides how much is in it, and what waits stays in the settings file.
const MAX_WAITING: usize = 100;
const MAX_WAITING_SIZE: usize = 256 << 10;
const MAX_OPTIONS: usize = 50;
const MAX_ENTRIES: usize = 200;

// An extension that the person installed, as far as a backup is concerned.
pub struct Installed {
    id: String,
    name: String,
    version: String,
    is_on: bool,
    // FerrisTube turned it off, and only the person turns it on again.
    has_trouble: bool,
    info: &'static Info,
    places: Vec<CardPlace>,
}

impl From<&UserExtension> for Installed {
    fn from(extension: &UserExtension) -> Self {
        Self {
            id: extension.id.to_string(),
            name: extension.name.to_string(),
            version: extension.manifest.version.to_string(),
            is_on: extension.is_on,
            has_trouble: !extension.is_on && extension.trouble.is_some(),
            info: extension.info,
            places: extension.places().collect(),
        }
    }
}

impl Installed {
    // Whether its cards can go there today.
    fn has(&self, place: CardPlace) -> bool {
        place == CardPlace::Hidden || self.places.contains(&place)
    }
}

// Never the extensions themselves, their keys, or what they have saved.
pub fn read(settings: &Settings, installed: &[Installed]) -> Map<String, Value> {
    let saved = &settings.user_extensions;
    let each = installed.iter().map(|extension| {
        let preference = saved.each.get(&extension.id).copied().unwrap_or_default();
        let about = json!({
            "name": extension.name,
            "version": extension.version,
            "is_on": extension.is_on || extension.has_trouble,
            "options": read_options(extension.info, settings),
            "places": {
                "place": preference.place,
                "corner": preference.corner,
                "is_folded_on_video": preference.is_folded_on_video,
                "is_folded_beside": preference.is_folded_beside,
                "fades": preference.fades,
                "hides_spots": preference.hides_spots,
            },
        });
        (extension.id.clone(), about)
    });
    let each: Map<_, _> = each.collect();
    Map::from_iter([(HIDES.to_owned(), json!(saved.hides_on_video)), (INSTALLED.to_owned(), Value::Object(each))])
}

pub fn restore(saved: &Map<String, Value>, installed: &[Installed], restored: &mut Restored) {
    for (name, value) in saved {
        match (name.as_str(), value) {
            (HIDES, Value::Bool(hides)) => {
                let now = &mut restored.settings.user_extensions.hides_on_video;
                let has_changed = *now != *hides;
                *now = *hides;
                restored.count(true, has_changed);
            }
            (INSTALLED, Value::Object(each)) => restore_each(each, installed, restored),
            _ => restored.count(false, false),
        }
    }
}

fn restore_each(each: &Map<String, Value>, installed: &[Installed], restored: &mut Restored) {
    let mut size = 0;
    let before = take(&mut restored.settings.user_extensions.waiting);
    for (id, saved) in each {
        let Some(saved) = saved.as_object() else {
            restored.count(false, false);
            continue;
        };
        if let Some(extension) = installed.iter().find(|extension| extension.id == *id) {
            restore_installed(extension, saved, restored);
            continue;
        }
        let name = saved.get("name").and_then(Value::as_str).filter(|name| is_id(id) && is_label(name));
        let Some(name) = name.filter(|_| restored.settings.user_extensions.waiting.len() < MAX_WAITING) else {
            restored.count(false, false);
            continue;
        };
        let (waiting, left_out) = read_waiting(saved);
        restored.left_out += left_out;
        let own_size = json!(waiting).to_string().len();
        if size + own_size > MAX_WAITING_SIZE {
            restored.count(false, false);
            continue;
        }
        size += own_size;
        restored.count(true, before.get(id) != Some(&waiting));
        restored.missing.push(name.to_owned().into());
        restored.settings.user_extensions.waiting.insert(id.clone(), waiting);
    }
}

fn restore_installed(extension: &Installed, saved: &Map<String, Value>, restored: &mut Restored) {
    for (name, value) in saved {
        match (name.as_str(), value) {
            ("name" | "version", Value::String(_)) => {}
            ("is_on", Value::Bool(is_on)) => {
                let has_changed = *is_on != extension.is_on && !(*is_on && extension.has_trouble);
                if has_changed {
                    restored.switched.push((extension.id.clone().into(), *is_on));
                }
                restored.count(true, has_changed);
            }
            ("options", Value::Object(options)) => put_options(extension, options, restored),
            ("places", Value::Object(places)) => {
                let mut now = restored.settings.user_extensions.each.get(&extension.id).copied().unwrap_or_default();
                let (changed, left_out) = restore_places(places, &mut now, |place| extension.has(place));
                restored.changed += changed;
                restored.left_out += left_out;
                put_preference(extension, now, &mut restored.settings);
            }
            _ => restored.count(false, false),
        }
    }
}

fn put_options(extension: &Installed, options: &Map<String, Value>, restored: &mut Restored) {
    let info = extension.info;
    let mut choices = restored.settings.extensions.get(info.id).cloned().unwrap_or_default();
    restore_options(info, options, &mut choices, restored);
    if !choices.options.is_empty() {
        restored.settings.extensions.insert(info.id.to_owned(), choices);
    }
}

fn put_preference(extension: &Installed, new: Preference, settings: &mut Settings) {
    let each = &mut settings.user_extensions.each;
    if new == Preference::default() {
        each.remove(&extension.id);
    } else {
        each.insert(extension.id.clone(), new);
    }
}

// How many are different now, and how many were no use. What it may hear about private videos isn't among them: only the
// person allows that, for the extension in front of them.
fn restore_places(
    places: &Map<String, Value>,
    preference: &mut Preference,
    is_known: impl Fn(CardPlace) -> bool,
) -> (usize, usize) {
    let (mut changed, mut left_out) = (0, 0);
    for (name, value) in places {
        let before = *preference;
        let is_right = match name.as_str() {
            "place" => put(value, &mut preference.place, |place| place.is_none_or(&is_known)),
            "corner" => put(value, &mut preference.corner, |_| true),
            "is_folded_on_video" => put(value, &mut preference.is_folded_on_video, |_| true),
            "is_folded_beside" => put(value, &mut preference.is_folded_beside, |_| true),
            "fades" => put(value, &mut preference.fades, |_| true),
            "hides_spots" => put(value, &mut preference.hides_spots, |_| true),
            _ => false,
        };
        changed += usize::from(*preference != before);
        left_out += usize::from(!is_right);
    }
    (changed, left_out)
}

fn put<T: DeserializeOwned>(value: &Value, now: &mut T, fits: impl Fn(&T) -> bool) -> bool {
    let new = any(value).filter(fits);
    let is_right = new.is_some();
    if let Some(new) = new {
        *now = new;
    }
    is_right
}

// For an extension that isn't here, so its options can only be checked once it is.
fn read_waiting(saved: &Map<String, Value>) -> (Waiting, usize) {
    let part = |name| saved.get(name).and_then(Value::as_object);
    let mut waiting = Waiting::default();
    let mut left_out = 0;
    if let Some(places) = part("places") {
        (_, left_out) = restore_places(places, &mut waiting.preference, |_| true);
    }
    for (id, value) in part("options").into_iter().flatten() {
        match plain(value).filter(|_| is_id(id) && waiting.options.len() < MAX_OPTIONS) {
            Some(value) => {
                waiting.options.insert(id.clone(), value);
            }
            None => left_out += 1,
        }
    }
    (waiting, left_out)
}

// The value, if any kind of option could have it.
fn plain(value: &Value) -> Option<Value> {
    match value {
        Value::Bool(_) | Value::Number(_) => Some(value.clone()),
        Value::String(text) => (text.chars().count() <= MAX_ENTRY_LENGTH).then(|| value.clone()),
        Value::Array(entries) => {
            let is_right = |entry: &Entry| {
                let name = entry.name.as_deref().unwrap_or_default();
                entry.text.chars().count() <= MAX_ENTRY_LENGTH && name.chars().count() <= MAX_ENTRY_NAME
            };
            let entries = entries.iter().take(MAX_ENTRIES).filter_map(any::<Entry>).filter(is_right);
            Some(entries.map(|entry| json!(entry)).collect())
        }
        Value::Null | Value::Object(_) => None,
    }
}

// For an extension that was just installed. What it doesn't declare is left out for good.
pub fn use_waiting(extension: &UserExtension, cx: &mut App) {
    let settings = cx.global_mut::<Settings>();
    let Some(mut waiting) = settings.user_extensions.waiting.remove(extension.id.as_ref()) else { return };
    let extension = Installed::from(extension);
    let mut restored = Restored::new(settings);
    put_options(&extension, &waiting.options, &mut restored);
    waiting.preference.place = waiting.preference.place.filter(|place| extension.has(*place));
    put_preference(&extension, waiting.preference, &mut restored.settings);
    *settings = restored.settings;
    cx.global::<Settings>().save(cx);
}

// Nothing if all of them are installed.
pub fn describe_missing(names: &[SharedString]) -> Option<String> {
    const SHOWN: usize = 10;
    let (last, others) = names.get(..names.len().min(SHOWN))?.split_last()?;
    let more = names.len().saturating_sub(SHOWN);
    let list = if others.is_empty() { last.to_string() } else { format!("{}, {last}", others.join(", ")) };
    let list = if more > 0 { format!("{list} and {more} more") } else { list };
    Some(match names.len() {
        1 => format!("This extension isn't installed: {list}. FerrisTube uses its options once you install it."),
        _ => format!("These extensions aren't installed: {list}. FerrisTube uses their options once you install them."),
    })
}
