// Adapted from Aeri (GPL-3.0-only). See THIRD-PARTY.md.

use std::str;

use anyhow::{Context, Result};
use keyring::{Entry, Error};
use parking_lot::Mutex;

use crate::names::names;

const SERVICE: &str = "ferristube";
// Windows Credential Manager holds at most this much per entry, and a Google cookie is close to it. The others would take
// more, but nothing gets better by a second way.
const PART: usize = 2560;
// Starts an entry that only says where the parts are. The secrets are JSON, which never starts like this.
const POINTER: &str = "parts ";

// Windows' Credential Manager can lose writes that overlap.
static LOCK: Mutex<()> = Mutex::new(());

// Where the parts of a long secret are. New ones go to the other slot, and only count once the entry that
// everyone reads first says so. Ending halfway leaves the last secret whole.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Slot {
    A,
    B,
}

impl Slot {
    fn letter(self) -> char {
        match self {
            Self::A => 'a',
            Self::B => 'b',
        }
    }

    fn other(self) -> Self {
        match self {
            Self::A => Self::B,
            Self::B => Self::A,
        }
    }

    fn user(self, name: &str, part: usize) -> String {
        format!("{name} {}{}", self.letter(), part + 1)
    }

    fn pointer(self, count: usize) -> String {
        format!("{POINTER}{} {count}", self.letter())
    }

    // With the number of parts.
    fn read(entry: &[u8]) -> Option<(Self, usize)> {
        let (letter, count) = str::from_utf8(entry).ok()?.strip_prefix(POINTER)?.split_once(' ')?;
        let slot = [Self::A, Self::B].into_iter().find(|slot| letter.chars().eq([slot.letter()]))?;
        Some((slot, count.parse().ok()?))
    }
}

// How the first versions named what didn't fit in the first entry.
fn old_user(name: &str, part: usize) -> String {
    format!("{name} #{}", part + 2)
}

fn entry(user: &str) -> Result<Entry> {
    Ok(Entry::new(SERVICE, user)?)
}

fn get(user: &str) -> Result<Option<Vec<u8>>> {
    match entry(user)?.get_secret() {
        Ok(bytes) => Ok(Some(bytes)),
        Err(Error::NoEntry) => Ok(None),
        Err(error) => Err(error.into()),
    }
}

fn set(user: &str, bytes: &[u8]) -> Result<()> {
    Ok(entry(user)?.set_secret(bytes)?)
}

fn remove(user: &str) -> Result<()> {
    match entry(user)?.delete_credential() {
        Ok(()) | Err(Error::NoEntry) => Ok(()),
        Err(error) => Err(error.into()),
    }
}

pub fn load(name: &str) -> Result<Option<Vec<u8>>> {
    let _guard = LOCK.lock();
    let Some(mut secret) = get(name)? else { return Ok(None) };
    if let Some((slot, count)) = Slot::read(&secret) {
        secret.clear();
        for part in 0..count {
            secret.extend(get(&slot.user(name, part))?.context("a part of it is missing")?);
        }
        return Ok(Some(secret));
    }
    let mut last = secret.len();
    for part in 0.. {
        if last < PART {
            break;
        }
        let Some(bytes) = get(&old_user(name, part))? else { break };
        last = bytes.len();
        secret.extend(bytes);
    }
    Ok(Some(secret))
}

pub fn save(name: &str, secret: &[u8]) -> Result<()> {
    let _guard = LOCK.lock();
    let used = get(name)?.as_deref().and_then(Slot::read);
    let slot = used.map_or(Slot::A, |(slot, _)| slot.other());
    let mut count = 0;
    // Writing one entry can't end halfway.
    if secret.len() < PART {
        set(name, secret)?;
    } else {
        for part in secret.chunks(PART) {
            set(&slot.user(name, count), part)?;
            count += 1;
        }
        set(name, slot.pointer(count).as_bytes())?;
    }
    remove_from(count, |part| slot.user(name, part))?;
    remove_from(0, |part| slot.other().user(name, part))?;
    remove_from(0, |part| old_user(name, part))
}

pub fn delete(name: &str) -> Result<()> {
    let _guard = LOCK.lock();
    remove(name)?;
    for slot in [Slot::A, Slot::B] {
        remove_from(0, |part| slot.user(name, part))?;
    }
    remove_from(0, |part| old_user(name, part))
}

// Every secret whose name starts with this, for names that nobody knows any more. Only Windows can look for them.
pub fn delete_all(prefix: &str) -> Result<()> {
    let _guard = LOCK.lock();
    names(prefix, SERVICE)?.iter().try_for_each(|name| remove(name))
}

// The last one goes first, so that ending halfway leaves no gap that would hide the rest.
fn remove_from(first: usize, user: impl Fn(usize) -> String) -> Result<()> {
    let mut end = first;
    while get(&user(end))?.is_some() {
        end += 1;
    }
    (first..end).rev().try_for_each(|part| remove(&user(part)))
}
