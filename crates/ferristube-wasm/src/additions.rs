use std::collections::BTreeMap;

use anyhow::{Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Number, Value};

use crate::limits::{ADDED_DEPTH, ADDED_NAME, ADDED_TEXT, ADDITIONS};
use crate::permissions::Permissions;

const CONTEXT: &str = "playbackContext.";
// Of a name that isn't allowed, in the message about it.
const SHOWN: usize = 60;
// Larger whole numbers don't survive JSON everywhere.
const LARGEST: f64 = 9_007_199_254_740_991.0;

// What an extension adds to the request for a video: the names that lead to each value, with dots between them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Additions(BTreeMap<String, Value>);

impl Additions {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub(crate) fn check(&self) -> Result<()> {
        ensure!(self.0.len() <= ADDITIONS, "it adds more than {ADDITIONS} values to the request for a video");
        for (path, value) in &self.0 {
            let shown: String = path.escape_debug().take(SHOWN).collect();
            let Some(below) = path.strip_prefix(CONTEXT) else {
                bail!(
                    "\"{shown}\" can't be added to the request for a video, only values below \"playbackContext\" can"
                )
            };
            ensure!(
                below.split('.').count() <= ADDED_DEPTH && below.split('.').all(is_name),
                "\"{shown}\" isn't \"playbackContext\" with up to {ADDED_DEPTH} names of letters, digits and \"_\" \
                 below it"
            );
            ensure!(
                is_plain(value),
                "\"{path}\" has to be true, false, a number, or up to {ADDED_TEXT} letters, digits and signs such as \
                 -_=%"
            );
        }
        Ok(())
    }

    // The values that `other` doesn't have like this.
    pub(crate) fn beyond(&self, other: &Self) -> Self {
        let is_new = |(path, value): &(&String, &Value)| other.0.get(*path) != Some(*value);
        Self(self.0.iter().filter(is_new).map(|(path, value)| (path.clone(), value.clone())).collect())
    }

    // Each with its last name only, which says the most.
    pub(crate) fn in_words(&self) -> String {
        let word = |(path, value): (&String, &Value)| {
            let name = path.rsplit('.').next().unwrap_or(path);
            match value {
                Value::String(text) => format!("{name} = {text}"),
                value => format!("{name} = {value}"),
            }
        };
        self.0.iter().map(word).collect::<Vec<_>>().join(", ")
    }
}

fn is_name(name: &str) -> bool {
    (1..=ADDED_NAME).contains(&name.len()) && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

// Nothing that an address or somebody's name could be in.
fn is_plain(value: &Value) -> bool {
    let is_sign = |byte: u8| byte.is_ascii_alphanumeric() || b"-_.~=%+/".contains(&byte);
    match value {
        Value::Bool(_) => true,
        Value::Number(number) => Number::as_f64(number).is_some_and(|number| number.abs() <= LARGEST),
        Value::String(text) => {
            (1..=ADDED_TEXT).contains(&text.len()) && text.bytes().all(is_sign) && !text.contains("//")
        }
        _ => false,
    }
}

// Of all extensions that are on, by their names. If two want the same place, the first one gets it.
pub fn additions<'a>(wanting: impl Iterator<Item = (&'a str, &'a Permissions)>) -> Vec<(String, Value)> {
    let mut all: Vec<(&str, &String, &Value)> = Vec::new();
    for (name, permissions) in wanting {
        for (path, value) in &permissions.request.0 {
            match all.iter().find(|(_, taken, _)| overlap(taken, path)) {
                None => all.push((name, path, value)),
                Some((_, taken, same)) if *taken == path && *same == value => {}
                Some((first, ..)) => {
                    log::warn!("{first} and {name} both add {path} to the request for a video, so only {first} does");
                }
            }
        }
    }
    all.into_iter().map(|(_, path, value)| (path.clone(), value.clone())).collect()
}

// Whether one is the other, or lies in it.
fn overlap(one: &str, other: &str) -> bool {
    let is_in = |inner: &str, outer: &str| inner.strip_prefix(outer).is_some_and(|rest| rest.starts_with('.'));
    one == other || is_in(one, other) || is_in(other, one)
}
