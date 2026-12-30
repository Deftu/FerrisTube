use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Result, ensure};
use ferristube_extension::{MAX_ENTRY_LENGTH, Value};
use serde::Deserialize;
use url::Url;

use crate::bindings::types::Setting;
use crate::limits::{CHOICES, LABEL, SETTINGS, TEXT};
use crate::site::is_safe;
use crate::text::{is_longer, is_plain};

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SettingInfo {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    pub kind: SettingKind,
}

// The same kinds as the ones of the built-in extensions.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase", deny_unknown_fields)]
pub enum SettingKind {
    Heading,
    Switch {
        default: bool,
    },
    Choice {
        choices: Vec<ChoiceInfo>,
        default: String,
    },
    Number {
        min: f64,
        max: f64,
        step: f64,
        #[serde(default)]
        unit: String,
        default: f64,
    },
    // Kept with the sign-in, never in the settings file. The address is where to get one.
    Secret {
        label: String,
        address: String,
    },
    Text {
        #[serde(default)]
        hint: String,
    },
    List {
        #[serde(default)]
        hint: String,
    },
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChoiceInfo {
    pub id: String,
    pub name: String,
}

pub fn check(settings: &[SettingInfo]) -> Result<()> {
    ensure!(settings.len() <= SETTINGS, "it has more than {SETTINGS} settings");
    let mut ids = BTreeSet::new();
    for setting in settings {
        let id = &setting.id;
        ensure!(is_id(id), "\"{id}\" can't be the id of a setting");
        ensure!(ids.insert(id), "two settings have the id \"{id}\"");
        ensure!(is_label(&setting.name), "the name of the setting \"{id}\" is empty or too long");
        let description = setting.description.as_deref().unwrap_or_default();
        ensure!(is_plain(description) && !is_longer(description, TEXT), "the description of \"{id}\" is too long");
        ensure!(setting.kind.is_usable(), "the setting \"{id}\" doesn't add up");
    }
    Ok(())
}

// Every setting with a value. What is missing or of the wrong kind has its default.
pub fn values(
    settings: &[SettingInfo],
    saved: &BTreeMap<String, Value>,
    secrets: &BTreeMap<String, String>,
) -> BTreeMap<String, Setting> {
    let value = |setting: &SettingInfo| {
        let saved = saved.get(&setting.id);
        let value = match (&setting.kind, saved) {
            (SettingKind::Heading, _) => return None,
            (SettingKind::Switch { .. }, Some(Value::Switch(is_on))) => Setting::Switch(*is_on),
            (SettingKind::Switch { default }, _) => Setting::Switch(*default),
            (SettingKind::Choice { choices, .. }, Some(Value::Choice(id))) if choices.iter().any(|it| it.id == *id) => {
                Setting::Text(id.clone())
            }
            (SettingKind::Choice { default, .. }, _) => Setting::Text(default.clone()),
            (SettingKind::Number { min, max, .. }, Some(Value::Number(number))) if number.is_finite() => {
                Setting::Number(number.clamp(*min, *max))
            }
            (SettingKind::Number { default, .. }, _) => Setting::Number(*default),
            (SettingKind::Secret { .. }, _) => Setting::Text(secrets.get(&setting.id)?.clone()),
            (SettingKind::Text { .. }, Some(Value::Choice(text))) if !is_longer(text, MAX_ENTRY_LENGTH) => {
                Setting::Text(text.clone())
            }
            (SettingKind::Text { .. }, _) => Setting::Text(String::new()),
            (SettingKind::List { .. }, Some(Value::List(entries))) => {
                Setting::Words(entries.iter().map(|entry| entry.text.clone()).collect())
            }
            (SettingKind::List { .. }, _) => Setting::Words(Vec::new()),
        };
        Some((setting.id.clone(), value))
    };
    settings.iter().filter_map(value).collect()
}

impl SettingKind {
    fn is_usable(&self) -> bool {
        match self {
            Self::Heading | Self::Switch { .. } => true,
            Self::Choice { choices, default } => {
                (1..=CHOICES).contains(&choices.len())
                    && choices.iter().all(|choice| is_id(&choice.id) && is_label(&choice.name))
                    && choices.iter().any(|choice| choice.id == *default)
            }
            Self::Number { min, max, step, unit, default } => {
                [min, max, step, default].into_iter().all(|number| number.is_finite())
                    && min < max
                    && (min..=max).contains(&default)
                    && *step > 0.0
                    && is_hint(unit)
            }
            Self::Secret { label, address } => is_label(label) && Url::parse(address).is_ok_and(|url| is_safe(&url)),
            Self::Text { hint } | Self::List { hint } => is_hint(hint),
        }
    }
}

// Small letters, digits and hyphens, from a letter on.
pub fn is_id(id: &str) -> bool {
    let is_allowed = |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-';
    id.len() <= 40 && id.starts_with(|first: char| first.is_ascii_lowercase()) && id.bytes().all(is_allowed)
}

pub fn is_label(label: &str) -> bool {
    !label.trim().is_empty() && is_hint(label)
}

fn is_hint(hint: &str) -> bool {
    is_plain(hint) && !hint.contains('\n') && !is_longer(hint, LABEL)
}
