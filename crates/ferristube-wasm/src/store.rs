use std::collections::BTreeMap;
use std::fs::{File, rename, write};
use std::io::{ErrorKind, Read};
use std::path::PathBuf;
use std::time::Instant;

use anyhow::{Context, Result};
use serde_json::{from_slice, to_vec};

use crate::bindings::types::Refusal;
use crate::limits::{STORE, STORE_KEY, STORE_KEYS, STORE_PAUSE};

pub struct Store {
    path: PathBuf,
    entries: BTreeMap<String, String>,
    size: usize,
    // When the changes have to be on disk.
    due: Option<Instant>,
}

impl Store {
    pub fn open(path: PathBuf) -> Self {
        let entries = read(&path).unwrap_or_else(|error| {
            log::warn!("an extension's store is damaged and starts empty: {error:#}");
            BTreeMap::new()
        });
        let size = entries.iter().map(|(key, value)| key.len() + value.len()).sum();
        Self { path, entries, size, due: None }
    }

    pub fn get(&self, key: &str) -> Option<&String> {
        self.entries.get(key)
    }

    pub fn keys(&self) -> impl Iterator<Item = &String> {
        self.entries.keys()
    }

    pub fn set(&mut self, key: String, value: String) -> Result<(), Refusal> {
        let old = self.entries.get(&key).map(|value| key.len() + value.len());
        let size = self.size - old.unwrap_or_default() + key.len() + value.len();
        if key.len() > STORE_KEY {
            return Err(Refusal::TooBig(format!("a key can have {STORE_KEY} bytes")));
        }
        if size > STORE || old.is_none() && self.entries.len() >= STORE_KEYS {
            return Err(Refusal::TooBig(format!("the store holds {STORE_KEYS} keys and {} KB", STORE >> 10)));
        }
        self.size = size;
        self.entries.insert(key, value);
        self.change();
        Ok(())
    }

    pub fn remove(&mut self, key: &str) {
        if let Some(value) = self.entries.remove(key) {
            self.size -= key.len() + value.len();
            self.change();
        }
    }

    pub fn due(&self) -> Option<Instant> {
        self.due
    }

    // Never makes the folder, so that a store that was removed stays removed.
    pub fn save(&mut self) -> Result<()> {
        if self.due.take().is_none() {
            return Ok(());
        }
        let partial = self.path.with_extension("partial");
        write(&partial, to_vec(&self.entries)?)?;
        rename(partial, &self.path).context("saving an extension's store")
    }

    fn change(&mut self) {
        self.due.get_or_insert_with(|| Instant::now() + STORE_PAUSE);
    }
}

fn read(path: &PathBuf) -> Result<BTreeMap<String, String>> {
    let mut data = Vec::new();
    match File::open(path) {
        // JSON writes a character with up to six.
        Ok(file) => file.take(8 * STORE as u64).read_to_end(&mut data)?,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(BTreeMap::new()),
        Err(error) => return Err(error.into()),
    };
    Ok(from_slice(&data)?)
}
