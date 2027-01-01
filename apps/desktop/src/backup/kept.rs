use ferristube_backend::downloads::qualities;
use ferristube_extension::{
    Entry as ListEntry, Info, Kind, MAX_ENTRY_LENGTH, OptionInfo, Options, Value as OptionValue,
};
use gpui::SharedString;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};

use super::installed::{self, Installed};
use crate::app_icon::AppIcon;
use crate::extensions::{Choices, is_on};
use crate::feel::{FRAME_RATES, SCROLL_SPEEDS, SEE_THROUGH, SIZES, SPEEDS, TOOLTIP_DELAYS};
use crate::former_extension::{FOLDER, FORMER, adopt};
use crate::key_press::KeyPress;
use crate::player::LookOption;
use crate::saved_playback::{PICTURE, QUALITIES, SPEEDS as SPEEDS_OF_VIDEOS, WHEEL_STEPS};
use crate::settings::Settings;
use crate::shortcuts::Entry;
use crate::start_page::StartPage;

const MAX_CODE: usize = 35;
pub const MAX_ENTRY_NAME: usize = 200;

// Tells others what the person does, so only they can switch it on.
const DISCORD: &str = "discord";
const DISLIKES: (&str, &str) = ("return-dislike", "shares-ratings");

// The settings as they are in a backup. Only what is listed here gets into the file and out of it, so that
// nothing about the person or this computer can slip in.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Kept {
    settings: Map<String, Value>,
    extensions: Map<String, Value>,
    // The ones that the person installed. A version that doesn't know this part reads the rest.
    user_extensions: Map<String, Value>,
}

struct Setting {
    name: &'static str,
    read: fn(&Settings) -> Value,
    // Whether the value made sense.
    write: fn(&mut Settings, &Value) -> bool,
}

macro_rules! setting {
    ($name:literal, $($field:ident).+, $check:expr) => {
        Setting {
            name: $name,
            read: |settings| json!(settings.$($field).+),
            write: |settings, value| {
                let Some(value) = $check(value) else { return false };
                settings.$($field).+ = value;
                true
            },
        }
    };
}

const SETTINGS: &[Setting] = &[
    setting!("volume", volume, |value| number(value, 0.0, 1.0)),
    setting!("is_muted", is_muted, any),
    setting!("stable_volume", stable_volume, any),
    setting!("voice_boost", voice_boost, any),
    setting!("theater", theater, any),
    setting!("guide_open", guide_open, any),
    setting!("subscriptions_as_list", subscriptions_as_list, any),
    setting!("autoplay", autoplay, any),
    setting!("resumes", resumes, any),
    setting!("media_controls", media_controls, any),
    setting!("plays_on_hover", plays_on_hover, any),
    setting!("playback.quality", playback.quality, |value| {
        any(value).filter(|quality: &Option<u32>| quality.is_none_or(|rows| QUALITIES.contains(&rows)))
    }),
    setting!("playback.av1", playback.av1, choice),
    setting!("playback.speed", playback.speed, |value| any(value).filter(|speed| SPEEDS_OF_VIDEOS.contains(speed))),
    setting!("playback.picture.brightness", playback.picture.brightness, |value| part(value, 0)),
    setting!("playback.picture.contrast", playback.picture.contrast, |value| part(value, 1)),
    setting!("playback.picture.saturation", playback.picture.saturation, |value| part(value, 2)),
    setting!("playback.picture.sharpness", playback.picture.sharpness, |value| part(value, 3)),
    setting!("playback.prefers_original_audio", playback.prefers_original_audio, any),
    setting!("playback.continues_music", playback.continues_music, any),
    setting!("playback.shows_time_left", playback.shows_time_left, any),
    setting!("playback.stops_at_end", playback.stops_at_end, any),
    setting!("playback.starts_in_theater", playback.starts_in_theater, any),
    setting!("playback.wheel_changes_volume", playback.wheel_changes_volume, any),
    setting!("playback.wheel_step", playback.wheel_step, |value| any(value).filter(|step| WHEEL_STEPS.contains(step))),
    setting!("playback.screenshots.keep", playback.screenshots.keep, choice),
    setting!("hdr", hdr, any),
    setting!("hdr_everywhere", hdr_everywhere, any),
    setting!("start_page", start_page, |value| {
        // One that this version doesn't have would become the default one.
        any::<StartPage>(value).filter(|page| json!(page) == *value)
    }),
    setting!("clean_links", clean_links, any),
    setting!("exact_dates", exact_dates, any),
    setting!("looks_for_updates", looks_for_updates, any),
    Setting { name: "shortcuts", read: |settings| json!(settings.shortcuts), write: write_shortcuts },
    setting!("mini_width", mini_width, |value| number(value, 200.0, 4000.0)),
    setting!("animates_full_screen", animates_full_screen, any),
    setting!("full_screen_speed", full_screen_speed, |value| number(value, 100.0, 800.0)),
    setting!("captions.is_on", captions.is_on, any),
    setting!("captions.language", captions.language, code),
    setting!("captions.is_translated", captions.is_translated, any),
    setting!("captions.includes_auto_generated", captions.includes_auto_generated, any),
    Setting { name: "captions.look", read: read_look, write: write_look },
    setting!("app_icon", app_icon, |value| { any::<AppIcon>(value).filter(|icon| json!(icon) == *value) }),
    setting!("appearance", appearance, any),
    setting!("feel.frame_rate", feel.frame_rate, choice),
    setting!("feel.custom_frame_rate", feel.custom_frame_rate, |value| whole(value, FRAME_RATES)),
    setting!("feel.slows_behind", feel.slows_behind, any),
    setting!("feel.slows_on_battery", feel.slows_on_battery, any),
    setting!("feel.shows_frame_rate", feel.shows_frame_rate, any),
    setting!("feel.animations", feel.animations, choice),
    setting!("feel.animation_speed", feel.animation_speed, |value| whole(value, SPEEDS)),
    setting!("feel.smooth_scrolling", feel.smooth_scrolling, any),
    setting!("feel.scrolling_speed", feel.scrolling_speed, |value| whole(value, SCROLL_SPEEDS)),
    setting!("feel.middle_click_scrolling", feel.middle_click_scrolling, any),
    setting!("feel.see_through", feel.see_through, |value| whole(value, SEE_THROUGH)),
    setting!("feel.size", feel.size, |value| any(value).filter(|size| SIZES.contains(size))),
    setting!("feel.per_row", feel.per_row, choice),
    setting!("feel.tooltips", feel.tooltips, any),
    setting!("feel.tooltip_delay", feel.tooltip_delay, |value| whole(value, TOOLTIP_DELAYS)),
    setting!("feel.opens_as", feel.opens_as, choice),
    setting!("feel.stays_on_top", feel.stays_on_top, any),
    setting!("feel.starts_with_windows", feel.starts_with_windows, any),
    setting!("language", language, code),
    setting!("page_direction", page_direction, choice),
    setting!("location", location, code),
    setting!("restricted_mode", restricted_mode, any),
    setting!("desktop_notifications", desktop_notifications, any),
    setting!("keeps_running", keeps_running, any),
    setting!("continues_in_pip", continues_in_pip, any),
    setting!("downloads.quality", downloads.quality, |value| {
        any(value)
            .filter(|quality: &Option<_>| quality.as_ref().is_none_or(|chosen| qualities().any(|it| it == *chosen)))
    }),
    setting!("downloads.takes_original_audio", downloads.takes_original_audio, any),
    setting!("downloads.has_captions", downloads.has_captions, any),
    setting!("downloads.has_comments", downloads.has_comments, any),
    setting!("downloads.exports_details", downloads.exports_details, any),
];

pub fn any<T: DeserializeOwned>(value: &Value) -> Option<T> {
    T::deserialize(value).ok()
}

// One that this version doesn't have would become the default one.
fn choice<T: DeserializeOwned + Serialize>(value: &Value) -> Option<T> {
    any(value).filter(|choice| json!(choice) == *value)
}

fn whole(value: &Value, (min, max): (u16, u16)) -> Option<u16> {
    any(value).filter(|number| (min..=max).contains(number))
}

fn number(value: &Value, min: f64, max: f64) -> Option<f32> {
    value.as_f64().filter(|number| (min..=max).contains(number)).map(|number| number as f32)
}

fn part(value: &Value, index: usize) -> Option<f32> {
    let (min, max) = PICTURE[index].range;
    number(value, f64::from(min), f64::from(max))
}

// Of a language or a country. It becomes a part of requests.
fn code(value: &Value) -> Option<Option<String>> {
    any(value).filter(|code: &Option<String>| {
        code.as_ref().is_none_or(|code| {
            let is_right = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.');
            (1..=MAX_CODE).contains(&code.len()) && code.bytes().all(is_right)
        })
    })
}

fn look_name(option: LookOption) -> String {
    json!(option).as_str().unwrap_or_default().to_owned()
}

fn read_look(settings: &Settings) -> Value {
    let look = &settings.captions.look;
    let values = LookOption::ALL.into_iter().map(|option| (look_name(option), json!(look.chosen(option).0)));
    let mut values: Map<_, _> = values.collect();
    let fixed = LookOption::ALL.into_iter().filter(|option| look.is_fixed(*option)).map(|option| json!(option));
    values.insert("fixed".into(), fixed.collect());
    Value::Object(values)
}

fn write_look(settings: &mut Settings, value: &Value) -> bool {
    let (look, mut is_right) = (&mut settings.captions.look, value.is_object());
    for option in LookOption::ALL {
        let Some(value) = value.get(look_name(option)) else { continue };
        match option.choices().iter().find(|(known, _)| value.as_u64() == Some(u64::from(*known))) {
            Some((known, _)) => look.set(option, *known),
            None => is_right = false,
        }
    }
    match value.get("fixed").map(any::<Vec<LookOption>>) {
        Some(Some(fixed)) => LookOption::ALL.into_iter().for_each(|it| look.fix(it, fixed.contains(&it))),
        Some(None) => is_right = false,
        None => {}
    }
    is_right
}

// An action that isn't in the file has its usual keys there.
fn write_shortcuts(settings: &mut Settings, value: &Value) -> bool {
    let Some(saved) = value.as_object() else { return false };
    let can_change = |entry: &&Entry| !entry.is_fixed();
    let mut is_right = saved.keys().all(|id| Entry::all().filter(can_change).any(|entry| entry.id == id));
    let today = json!(settings.shortcuts);
    settings.shortcuts.clear();
    for entry in Entry::all().filter(can_change) {
        let Some(keys) = saved.get(entry.id) else { continue };
        let keys = read_keys(entry, keys).or_else(|| {
            is_right = false;
            read_keys(entry, &today[entry.id])
        });
        if let Some(keys) = keys {
            settings.shortcuts.set(entry, &keys);
        }
    }
    is_right
}

fn read_keys(entry: &Entry, value: &Value) -> Option<Vec<KeyPress>> {
    let mut keys = Vec::new();
    for key in value.as_array()? {
        let press = KeyPress::parse(key.as_str()?).filter(|press| entry.can_have(press))?;
        if !keys.contains(&press) {
            keys.push(press);
        }
    }
    Some(keys)
}

// What the settings are after a restore.
pub struct Restored {
    pub settings: Settings,
    pub changed: usize,
    // How much of the file was no use.
    pub left_out: usize,
    // Extensions that go on or off.
    pub switched: Vec<(SharedString, bool)>,
    // The names of extensions that aren't installed here.
    pub missing: Vec<SharedString>,
}

impl Restored {
    pub fn new(now: &Settings) -> Self {
        Self { settings: now.clone(), changed: 0, left_out: 0, switched: Vec::new(), missing: Vec::new() }
    }

    pub fn count(&mut self, is_right: bool, has_changed: bool) {
        self.changed += usize::from(has_changed);
        self.left_out += usize::from(!is_right);
    }
}

impl Kept {
    pub fn of(settings: &Settings, infos: &[&'static Info], installed: &[Installed]) -> Self {
        let own = SETTINGS.iter().map(|setting| (setting.name.to_owned(), rounded((setting.read)(settings))));
        let extensions = infos.iter().filter(|info| info.id != DISCORD).map(|info| {
            let is_on = is_on(info, &settings.extensions);
            (info.id.to_owned(), json!({"is_on": is_on, "options": read_options(info, settings)}))
        });
        let user_extensions = installed::read(settings, installed);
        Self { settings: own.collect(), extensions: extensions.collect(), user_extensions }
    }

    // Nothing if there are no settings in the file.
    pub fn read(file: &Value) -> Option<Self> {
        let part = |name| file.get(name).and_then(Value::as_object).cloned();
        let (settings, extensions, user_extensions) = (part("settings"), part("extensions"), part("user_extensions"));
        (settings.is_some() || extensions.is_some() || user_extensions.is_some()).then(|| Self {
            settings: settings.unwrap_or_default(),
            extensions: extensions.unwrap_or_default(),
            user_extensions: user_extensions.unwrap_or_default(),
        })
    }

    pub fn restore(&self, now: &Settings, infos: &[&'static Info], installed: &[Installed]) -> Restored {
        let mut restored = Restored::new(now);
        for (name, value) in &self.settings {
            let Some(setting) = SETTINGS.iter().find(|setting| setting.name == name) else {
                restored.count(false, false);
                continue;
            };
            let before = (setting.read)(&restored.settings);
            let is_right = (setting.write)(&mut restored.settings, value);
            restored.count(is_right, before != (setting.read)(&restored.settings));
        }
        for (id, saved) in self.extensions.iter().filter(|(id, _)| *id != FORMER) {
            let info = infos.iter().find(|info| info.id == id && info.id != DISCORD);
            match (info, saved.as_object()) {
                (Some(info), Some(saved)) => restore_extension(info, saved, &mut restored),
                _ => restored.count(false, false),
            }
        }
        // After the others, because it hides what it hid through one of them.
        if let Some(former) = self.extensions.get(FORMER) {
            restore_former(former, infos, &mut restored);
        }
        installed::restore(&self.user_extensions, installed, &mut restored);
        // It's on by default, so the extension alone would switch it on.
        if !shares_dislikes(now, infos) && shares_dislikes(&restored.settings, infos) {
            let choices = restored.settings.extensions.entry(DISLIKES.0.to_owned()).or_default();
            choices.options.set(DISLIKES.1, OptionValue::Switch(false));
        }
        restored
    }
}

// From before its options moved.
fn restore_former(saved: &Value, infos: &[&'static Info], restored: &mut Restored) {
    let Some(options) = saved.get("options").and_then(Value::as_object) else { return restored.count(false, false) };
    let was_on = saved.get("is_on").and_then(Value::as_bool).unwrap_or(true);
    let before = Kept::of(&restored.settings, infos, &[]);
    let mut options = options.clone();
    restored.left_out += usize::from(options.remove(FOLDER).is_some());
    restored.left_out += adopt(was_on, &options, &mut restored.settings);
    let after = Kept::of(&restored.settings, infos, &[]);
    let differing = |before: &Map<String, Value>, after: &Map<String, Value>| {
        after.iter().filter(|(name, value)| before.get(*name) != Some(value)).count()
    };
    restored.changed += differing(&before.settings, &after.settings);
    restored.changed += after
        .extensions
        .iter()
        .filter_map(|(id, extension)| {
            let options = |extension: &Value| extension.get("options").and_then(Value::as_object).cloned();
            Some(differing(&options(before.extensions.get(id)?)?, &options(extension)?))
        })
        .sum::<usize>();
}

fn restore_extension(info: &Info, saved: &Map<String, Value>, restored: &mut Restored) {
    let was_on = is_on(info, &restored.settings.extensions);
    let mut choices = restored.settings.extensions.get(info.id).cloned().unwrap_or_default();
    for (name, value) in saved {
        match (name.as_str(), value) {
            ("is_on", Value::Bool(is_on)) => {
                if *is_on != was_on {
                    choices.is_on = Some(*is_on);
                }
                restored.count(true, *is_on != was_on);
            }
            ("options", Value::Object(options)) => restore_options(info, options, &mut choices, restored),
            _ => restored.count(false, false),
        }
    }
    restored.settings.extensions.insert(info.id.to_owned(), choices);
}

pub fn restore_options(info: &Info, saved: &Map<String, Value>, choices: &mut Choices, restored: &mut Restored) {
    for (id, value) in saved {
        let option = info.options.iter().find(|option| option.id == id && !is_personal(info, option));
        let Some((option, new)) = option.and_then(|option| Some((option, write_option(info, option, value)?))) else {
            restored.count(false, false);
            continue;
        };
        let before = read_option(info, option, &choices.options);
        let mut options = choices.options.clone();
        options.set(option.id, new);
        // What is the default today stays unset, so that it follows a better default later.
        let after = read_option(info, option, &options);
        let is_whole = !matches!(option.kind, Kind::List { .. }) || after.as_ref() == Some(value);
        restored.count(is_whole, before != after);
        if before != after {
            choices.options = options;
        }
    }
}

fn is_personal(info: &Info, option: &OptionInfo) -> bool {
    (info.id, option.id) == DISLIKES
}

fn shares_dislikes(settings: &Settings, infos: &[&'static Info]) -> bool {
    infos.iter().find(|info| info.id == DISLIKES.0).is_some_and(|info| {
        let unchanged = Options::default();
        let options = settings.extensions.get(info.id).map_or(&unchanged, |choices| &choices.options);
        is_on(info, &settings.extensions) && options.is_on(info, DISLIKES.1)
    })
}

pub fn read_options(info: &Info, settings: &Settings) -> Map<String, Value> {
    let unchanged = Options::default();
    let options = settings.extensions.get(info.id).map_or(&unchanged, |choices| &choices.options);
    let values = info.options.iter();
    values.filter_map(|option| Some((option.id.to_owned(), read_option(info, option, options)?))).collect()
}

fn read_option(info: &Info, option: &OptionInfo, options: &Options) -> Option<Value> {
    if is_personal(info, option) {
        return None;
    }
    Some(match option.kind {
        Kind::Heading | Kind::Secret { .. } => return None,
        Kind::Switch { .. } => json!(options.is_on(info, option.id)),
        Kind::Choice { .. } => json!(options.choice(info, option.id)),
        Kind::Text { .. } => json!(options.text(info, option.id)),
        Kind::Number { .. } => rounded(json!(options.number(info, option.id))),
        Kind::List { .. } => options.list(info, option.id).map(|entry| json!(entry)).collect(),
    })
}

fn write_option(info: &Info, option: &OptionInfo, value: &Value) -> Option<OptionValue> {
    match option.kind {
        Kind::Heading | Kind::Secret { .. } => None,
        Kind::Switch { .. } => value.as_bool().map(OptionValue::Switch),
        Kind::Choice { choices, .. } => {
            let chosen = value.as_str().filter(|chosen| choices.iter().any(|choice| choice.id == *chosen));
            chosen.map(|chosen| OptionValue::Choice(chosen.to_owned()))
        }
        Kind::Text { .. } => {
            let text = value.as_str().filter(|text| text.chars().count() <= MAX_ENTRY_LENGTH);
            text.map(|text| OptionValue::Choice(text.to_owned()))
        }
        Kind::Number { min, max, .. } => {
            value.as_f64().filter(|number| (min..=max).contains(number)).map(OptionValue::Number)
        }
        Kind::List { .. } => {
            let saved = value.as_array()?;
            let mut options = Options::default();
            for entry in saved.iter().filter_map(any::<ListEntry>) {
                if entry.name.as_ref().is_none_or(|name| name.chars().count() <= MAX_ENTRY_NAME) {
                    options.add(info, option.id, entry);
                }
            }
            let entries: Vec<_> = options.list(info, option.id).cloned().collect();
            (saved.is_empty() || !entries.is_empty()).then_some(OptionValue::List(entries))
        }
    }
}

// Without the digits that only come from how the computer stores a fraction.
fn rounded(value: Value) -> Value {
    match value.as_f64().filter(|_| value.is_f64()) {
        Some(number) => json!((number * 1000.0).round() / 1000.0),
        None => value,
    }
}
