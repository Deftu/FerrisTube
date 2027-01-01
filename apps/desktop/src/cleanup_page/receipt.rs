use std::collections::HashSet;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use ferristube_account::{Account, ProfileKey, SessionId};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use serde::{Deserialize, Serialize};

use super::list_name::ListName;

const MAX_RECEIPTS: usize = 20;
const MAX_SIZE: u64 = 8 << 20;

// What was taken out of a list. It's on disk before the first change, so that it can be undone later.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Receipt {
    // Milliseconds since 1970. Also the file's name.
    time: i64,
    owner: Owner,
    pub list: ListName,
    pub items: Vec<Item>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Item {
    pub id: String,
    pub name: String,
    // Private and deleted videos can't be added again.
    pub can_return: bool,
    pub state: State,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum State {
    InList,
    Removed,
    // YouTube was asked to change it, and the answer never came.
    Unsure,
}

// Whose list it was. The session is another one after signing in again, but the channel is the same.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Owner {
    session: SessionId,
    profile: Option<ProfileKey>,
    channel_id: Option<String>,
}

impl Owner {
    pub fn current(account: &Account) -> Option<Self> {
        let summary = account.summaries().into_iter().find(|summary| summary.is_current)?;
        let mut profiles = summary.google.iter().flat_map(|google| &google.profiles);
        let profile = profiles.find(|profile| Some(&profile.key) == summary.active.as_ref());
        Some(Self {
            session: summary.session,
            channel_id: profile.and_then(|profile| profile.channel_id.clone()),
            profile: summary.active,
        })
    }

    pub fn is(&self, other: &Self) -> bool {
        match (&self.channel_id, &other.channel_id) {
            (Some(one), Some(another)) => one == another,
            _ => self.session == other.session && self.profile == other.profile,
        }
    }
}

impl Receipt {
    pub fn new(owner: Owner, list: ListName, items: Vec<Item>) -> Self {
        Self { time: Timestamp::now().as_millisecond(), owner, list, items }
    }

    pub fn mark(&mut self, places: &[usize], state: State) {
        for place in places {
            self.items[*place].state = state;
        }
    }

    // "29 December 2026"
    pub fn day(&self) -> String {
        let time = Timestamp::from_millisecond(self.time).unwrap_or_default();
        time.to_zoned_datetime(TimeZone::system()).strftime("%-d %B %Y").to_string()
    }

    pub fn returnable(&self) -> impl Iterator<Item = (usize, &Item)> {
        self.items.iter().enumerate().filter(|(_, item)| item.can_return && item.state == State::Removed)
    }

    // Finds out about what was left unsure. Returns whether there was something.
    pub fn settle(&mut self, in_list: &HashSet<&str>) -> bool {
        let mut is_changed = false;
        for item in self.items.iter_mut().filter(|item| item.state == State::Unsure) {
            item.state = if in_list.contains(item.id.as_str()) { State::InList } else { State::Removed };
            is_changed = true;
        }
        is_changed
    }

    pub fn is_spent(&self) -> bool {
        self.items.iter().all(|item| item.state == State::InList)
    }

    pub fn delete(&self, folder: &Path) -> Result<()> {
        fs::remove_file(self.path(folder)).context("deleting a list of removed items")
    }

    fn path(&self, folder: &Path) -> PathBuf {
        folder.join(format!("{}.json", self.time))
    }

    pub fn save(&self, folder: &Path) -> Result<()> {
        fs::create_dir_all(folder)?;
        let path = self.path(folder);
        let partial = path.with_extension("partial");
        let mut file = File::create(&partial)?;
        file.write_all(&serde_json::to_vec(self)?)?;
        // The change comes right after, and has to be undoable even if the power goes out.
        file.sync_all()?;
        drop(file);
        fs::rename(partial, path).context("saving what is about to be removed")
    }

    // Newest first. The oldest ones are deleted.
    pub fn load_all(folder: &Path, owner: &Owner, list: ListName) -> Result<Vec<Self>> {
        if !folder.is_dir() {
            return Ok(Vec::new());
        }
        let mut receipts = Vec::new();
        for entry in fs::read_dir(folder)? {
            let path = entry?.path();
            if path.extension().is_some_and(|kind| kind == "json") {
                match Self::load(&path) {
                    Ok(receipt) => receipts.push(receipt),
                    Err(error) => log::warn!("a list of removed items is damaged: {error:#}"),
                }
            }
        }
        receipts.sort_unstable_by_key(|receipt| -receipt.time);
        for old in receipts.drain(MAX_RECEIPTS.min(receipts.len())..) {
            if let Err(error) = old.delete(folder) {
                log::warn!("an old list of removed items stays: {error:#}");
            }
        }
        receipts.retain(|receipt| receipt.list == list && receipt.owner.is(owner));
        Ok(receipts)
    }

    fn load(path: &Path) -> Result<Self> {
        ensure!(fs::metadata(path)?.len() <= MAX_SIZE, "it's too long");
        Ok(serde_json::from_slice(&fs::read(path)?)?)
    }
}
