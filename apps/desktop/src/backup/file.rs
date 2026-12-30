use std::collections::HashSet;
use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::path::Path;

use anyhow::{Context, Result, bail};
use csv::ReaderBuilder;
use jiff::ZonedDateTime;
use jiff::civil::Date;
use serde::Serialize;
use serde_json::{Value, from_slice, to_vec_pretty};

use super::channel::{Channel, MAX_CHANNELS};
use super::kept::Kept;
use crate::settings::Settings;

const FORMAT: &str = "ferristube-backup";
const VERSION: u64 = 1;
const MAX_SIZE: u64 = 8 << 20;
const MAX_COPIES: usize = 1000;
// How NewPipe calls YouTube. It can also follow other sites.
const NEWPIPE_YOUTUBE: i64 = 0;

#[derive(Serialize)]
struct Backup<'a> {
    format: &'static str,
    version: u64,
    saved_on: String,
    #[serde(flatten)]
    settings: Option<&'a Kept>,
    #[serde(skip_serializing_if = "Option::is_none")]
    subscriptions: Option<&'a [Channel]>,
}

pub fn file_name() -> String {
    format!("FerrisTube backup {}.json", ZonedDateTime::now().date())
}

pub fn save(path: &Path, settings: Option<&Kept>, subscriptions: Option<&[Channel]>) -> Result<()> {
    let saved_on = ZonedDateTime::now().date().to_string();
    let backup = Backup { format: FORMAT, version: VERSION, saved_on, settings, subscriptions };
    // Whatever goes wrong, a file that was there before stays whole.
    let partial = path.with_added_extension("partial");
    let written = fs::write(&partial, to_vec_pretty(&backup)?).and_then(|()| fs::rename(&partial, path));
    if written.is_err() {
        let _ = fs::remove_file(&partial);
    }
    written.context("writing the backup")
}

// Puts the settings of today next to the settings file. Never replaces an earlier copy.
pub fn keep_settings(settings: &Settings, path: &Path) -> Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let text = to_vec_pretty(settings)?;
    for number in 1..=MAX_COPIES {
        let end = if number == 1 { String::new() } else { format!("-{number}") };
        let copy = path.with_file_name(format!("settings-before-restore{end}.json"));
        match OpenOptions::new().write(true).create_new(true).open(copy) {
            Ok(mut file) => return file.write_all(&text).context("copying the settings"),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error).context("copying the settings"),
        }
    }
    bail!("there are too many copies of the settings")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    NotOpened,
    Empty,
    TooLarge,
    Damaged,
    Unknown,
    HasNothing,
}

impl Problem {
    pub fn text(self) -> &'static str {
        match self {
            Self::NotOpened => "This file couldn't be opened. Nothing was changed.",
            Self::Empty => "This file is empty. Nothing was changed.",
            Self::TooLarge => "This file is too large to be a backup. Nothing was changed.",
            Self::Damaged => "This file is damaged, so it can't be read. Nothing was changed.",
            Self::Unknown => {
                "This isn't a FerrisTube backup, a subscriptions.csv from Google Takeout or an export from NewPipe. \
                 Nothing was changed."
            }
            Self::HasNothing => "There are no settings and no channels in this file. Nothing was changed.",
        }
    }
}

// What is in a file, before any of it is used.
pub struct Opened {
    pub saved_on: Option<Date>,
    pub is_newer: bool,
    pub settings: Option<Kept>,
    pub channels: Option<Vec<Channel>>,
    // Lines that don't lead to a channel on YouTube.
    pub left_out: usize,
}

impl Opened {
    pub fn read(path: &Path) -> Result<Self, Problem> {
        let mut bytes = Vec::new();
        let file = File::open(path).map_err(|_| Problem::NotOpened)?;
        let size = file.metadata().map_err(|_| Problem::NotOpened)?.len();
        if size > MAX_SIZE {
            return Err(Problem::TooLarge);
        }
        // It could still be growing.
        file.take(MAX_SIZE + 1).read_to_end(&mut bytes).map_err(|_| Problem::NotOpened)?;
        if bytes.len() as u64 > MAX_SIZE {
            return Err(Problem::TooLarge);
        }
        let opened = Self::parse(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes))?;
        let has_channels = opened.channels.as_ref().is_some_and(|channels| !channels.is_empty());
        if opened.settings.is_none() && !has_channels { Err(Problem::HasNothing) } else { Ok(opened) }
    }

    fn parse(bytes: &[u8]) -> Result<Self, Problem> {
        match bytes.iter().find(|byte| !byte.is_ascii_whitespace()) {
            None => Err(Problem::Empty),
            Some(b'{' | b'[') => Self::parse_json(&from_slice(bytes).map_err(|_| Problem::Damaged)?),
            Some(_) => Self::parse_takeout(bytes),
        }
    }

    fn parse_json(file: &Value) -> Result<Self, Problem> {
        let list = file.get("subscriptions").and_then(Value::as_array);
        let text = |entry: &Value, name: &str| entry.get(name).and_then(Value::as_str).unwrap_or_default().to_owned();
        if file.get("format").and_then(Value::as_str) == Some(FORMAT) {
            let version = file.get("version").and_then(Value::as_u64).ok_or(Problem::Damaged)?;
            let channels = list
                .map(|list| collect(list.iter().map(|entry| Channel::new(&text(entry, "id"), &text(entry, "name")))));
            let (channels, left_out) = channels.map_or((None, 0), |(channels, left_out)| (Some(channels), left_out));
            return Ok(Self {
                saved_on: file.get("saved_on").and_then(Value::as_str).and_then(|day| day.parse().ok()),
                is_newer: version > VERSION,
                settings: Kept::read(file),
                channels,
                left_out,
            });
        }
        let is_newpipe = file.get("app_version").is_some() || file.get("app_version_int").is_some();
        let list = list.filter(|_| is_newpipe).ok_or(Problem::Unknown)?;
        Ok(Self::channels(list.iter().map(|entry| {
            let is_youtube = entry.get("service_id").and_then(Value::as_i64) == Some(NEWPIPE_YOUTUBE);
            Channel::at(&text(entry, "url"), &text(entry, "name")).filter(|_| is_youtube)
        })))
    }

    // The first line and the name of the file are in the language of the account, so only the IDs count.
    fn parse_takeout(bytes: &[u8]) -> Result<Self, Problem> {
        let mut reader = ReaderBuilder::new().has_headers(false).flexible(true).from_reader(bytes);
        let lines = reader.records().enumerate().map(|(index, line)| {
            let channel = line.ok().and_then(|line| {
                let name = line.iter().rfind(|field| !field.trim().is_empty() && !field.starts_with("http"))?;
                let id = line.get(0)?.trim();
                Channel::new(id, if name.trim() == id { "" } else { name })
            });
            (index, channel)
        });
        let opened = Self::channels(lines.filter(|(index, line)| *index > 0 || line.is_some()).map(|(_, line)| line));
        if opened.channels.as_ref().is_some_and(Vec::is_empty) { Err(Problem::Unknown) } else { Ok(opened) }
    }

    fn channels(found: impl Iterator<Item = Option<Channel>>) -> Self {
        let (channels, left_out) = collect(found);
        Self { saved_on: None, is_newer: false, settings: None, channels: Some(channels), left_out }
    }
}

// Every channel once, and how many lines weren't one.
fn collect(found: impl Iterator<Item = Option<Channel>>) -> (Vec<Channel>, usize) {
    let (mut channels, mut known, mut left_out) = (Vec::new(), HashSet::new(), 0);
    for channel in found {
        match channel {
            Some(channel) if channels.len() < MAX_CHANNELS => {
                if known.insert(channel.id.clone()) {
                    channels.push(channel);
                }
            }
            _ => left_out += 1,
        }
    }
    (channels, left_out)
}
