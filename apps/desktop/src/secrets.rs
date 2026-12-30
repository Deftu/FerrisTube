use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use anyhow::{Context as _, Result};
use ferristube_account_sys as vault;
use gpui::{App, Global};
use parking_lot::Mutex;

use crate::backend::Backend;

static NEXT: AtomicU64 = AtomicU64::new(1);
// The newest change of each key in the store. Held while writing, because changes can start out of order.
static WRITTEN: Mutex<BTreeMap<String, u64>> = Mutex::new(BTreeMap::new());

const NOT_READ: &str = "Your saved key couldn't be read. Add it again.";
const NOT_SAVED: &str = "Your key couldn't be saved. It works until you close the app.";
const NOT_REMOVED: &str = "Your key couldn't be removed. Try again.";

// Keys that the user gave to extensions. Observe it as a global to hear when one changes.
// It has no `Debug`, so that a key can't end up in a log.
pub struct Secrets {
    store: Store,
    entries: HashMap<String, Entry>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Store {
    // The system's credential store.
    System,
    // Forgets everything on exit.
    #[allow(dead_code, reason = "for trying the app without touching the real store")]
    Memory,
}

#[derive(Default)]
struct Entry {
    value: Option<Arc<str>>,
    problem: Option<&'static str>,
    // Which change it came from, so that a slow answer can't undo a newer one.
    change: u64,
}

impl Global for Secrets {}

impl Secrets {
    pub fn start(store: Store, cx: &mut App) {
        cx.set_global(Self { store, entries: HashMap::new() });
    }

    // Reads what was saved before. Until it's done, the key counts as not set.
    pub fn load(extension: &str, option: &str, cx: &mut App) {
        if cx.global::<Self>().store == Store::Memory {
            return;
        }
        let name = name(extension, option);
        let saved = cx.global::<Backend>().run_blocking({
            let name = name.clone();
            move || {
                let Some(saved) = vault::load(&name)? else { return Ok(None) };
                Ok(Some(Arc::from(String::from_utf8(saved).ok().context("a saved key is damaged")?)))
            }
        });
        cx.spawn(async move |cx| {
            let saved = saved.await;
            cx.update(|cx| {
                if cx.global::<Self>().entries.contains_key(&name) {
                    return;
                }
                let entry = match saved {
                    Ok(value) => Entry { value, ..Entry::default() },
                    Err(error) => {
                        log::warn!("couldn't read the key for {name}: {error:#}");
                        Entry { problem: Some(NOT_READ), ..Entry::default() }
                    }
                };
                cx.global_mut::<Self>().entries.insert(name, entry);
            });
        })
        .detach();
    }

    pub fn is_set(&self, extension: &str, option: &str) -> bool {
        self.get(extension, option).is_some()
    }

    // Whether it's known if there is one.
    pub fn is_known(&self, extension: &str, option: &str) -> bool {
        self.store == Store::Memory || self.entries.contains_key(&name(extension, option))
    }

    // Only for the service that the key belongs to. Never show or log it.
    pub fn get(&self, extension: &str, option: &str) -> Option<Arc<str>> {
        self.entries.get(&name(extension, option))?.value.clone()
    }

    // What went wrong with the last change, for the user to read.
    pub fn problem(&self, extension: &str, option: &str) -> Option<&'static str> {
        self.entries.get(&name(extension, option))?.problem
    }

    // Can be used at once. An empty one changes nothing.
    pub fn save(extension: &str, option: &str, secret: String, cx: &mut App) {
        let secret = secret.trim();
        if !secret.is_empty() {
            Self::change(name(extension, option), Some(secret.into()), cx);
        }
    }

    pub fn remove(extension: &str, option: &str, cx: &mut App) {
        Self::change(name(extension, option), None, cx);
    }

    // Deletes every key of an extension from the store, whether or not it still has an option for it. Blocks.
    pub fn eraser(extension: &str, options: &[String], cx: &App) -> impl FnOnce() -> Result<()> + Send + use<> {
        let this = cx.global::<Self>();
        let is_saved = this.store == Store::System;
        let change = NEXT.fetch_add(1, Ordering::Relaxed);
        let prefix = name(extension, "");
        let known = this.entries.keys().filter(|name| name.starts_with(&prefix)).cloned();
        let names: Vec<_> = options.iter().map(|option| name(extension, option)).chain(known).collect();
        move || {
            if !is_saved {
                return Ok(());
            }
            names.iter().try_for_each(|name| write(name, None, change))?;
            let _turn = WRITTEN.lock();
            vault::delete_all(&prefix)
        }
    }

    // For after `eraser`.
    pub fn forget(extension: &str, cx: &mut App) {
        let prefix = name(extension, "");
        cx.global_mut::<Self>().entries.retain(|name, _| !name.starts_with(&prefix));
    }

    fn change(name: String, value: Option<Arc<str>>, cx: &mut App) {
        let change = NEXT.fetch_add(1, Ordering::Relaxed);
        let entry = Entry { value: value.clone(), problem: None, change };
        let this = cx.global_mut::<Self>();
        let store = this.store;
        let before = this.entries.insert(name.clone(), entry).and_then(|entry| entry.value);
        if store == Store::Memory {
            return;
        }
        let written = cx.global::<Backend>().run_blocking({
            let (name, value) = (name.clone(), value.clone());
            move || write(&name, value.as_deref(), change)
        });
        cx.spawn(async move |cx| {
            let Err(error) = written.await else { return };
            log::warn!("couldn't change the key for {name}: {error:#}");
            cx.update(|cx| {
                let entry = cx.global_mut::<Self>().entries.get_mut(&name).filter(|entry| entry.change == change);
                let Some(entry) = entry else { return };
                if value.is_some() {
                    entry.problem = Some(NOT_SAVED);
                } else {
                    entry.value = before;
                    entry.problem = Some(NOT_REMOVED);
                }
            });
        })
        .detach();
    }
}

fn name(extension: &str, option: &str) -> String {
    format!("extension {extension} {option}")
}

fn write(name: &str, value: Option<&str>, change: u64) -> Result<()> {
    let mut written = WRITTEN.lock();
    if written.get(name).is_some_and(|&newest| newest > change) {
        return Ok(());
    }
    match value {
        Some(value) => vault::save(name, value.as_bytes())?,
        None => vault::delete(name)?,
    }
    written.insert(name.to_owned(), change);
    Ok(())
}
