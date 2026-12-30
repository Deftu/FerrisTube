use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::Context;
use ferristube_account::Identity;
use ferristube_innertube::{HistoryAction, HistoryTools};
use gpui::{App, Global, SharedString};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use tokio::task::spawn_blocking;

use crate::backend::Backend;
use crate::files::{read_file, write_file};
use crate::left_off::owner_key;

const FILE: &str = "past-searches.json";
// The history can be paused on another device at any time.
const TRUSTED: Duration = Duration::from_secs(10 * 60);
const MAX_KEPT: usize = 200;
const MAX_LENGTH: usize = 200;
// How many are offered before and after someone starts to type.
const SHOWN: usize = 10;
const SHOWN_MATCHES: usize = 4;

// What was searched for on this device. YouTube has a list of its own for an account, but no known way to ask for it.
#[derive(Clone)]
pub struct PastSearches(Arc<Kept>);

struct Kept {
    path: PathBuf,
    searches: Mutex<Searches>,
    // One write after the other.
    file: Mutex<()>,
}

#[derive(Default)]
struct Searches {
    // Whoever is signed in, or nothing.
    owner: Arc<str>,
    // The newest last.
    list: Vec<Search>,
    // Whether an account keeps its history, and when it said so.
    keeps: HashMap<Arc<str>, (bool, Instant)>,
    checks: HashSet<Arc<str>>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Search {
    #[serde(default)]
    owner: Arc<str>,
    text: SharedString,
    // It stays out of the file until it's known that the account keeps its history.
    #[serde(skip)]
    is_waiting: bool,
}

impl Global for PastSearches {}

impl PastSearches {
    // Its file is beside the app's settings.
    pub fn beside(settings: &Path, cx: &mut App) -> Self {
        if let Some(known) = cx.try_global::<Self>() {
            return known.clone();
        }
        let path = settings.with_file_name(FILE);
        let list = read_file(&path).unwrap_or_else(|error| {
            log::warn!("the past searches can't be read: {error:#}");
            Vec::new()
        });
        let searches = Searches { list, ..Searches::default() };
        let this = Self(Arc::new(Kept { path, searches: Mutex::new(searches), file: Mutex::default() }));
        this.follow_account(cx.global::<Backend>());
        cx.set_global(this.clone());
        this
    }

    // For when someone else is signed in, or nobody. What belongs to an account that is gone goes with it.
    pub fn follow_account(&self, backend: &Backend) {
        let account = backend.youtube.account();
        let sessions: Vec<_> = account.summaries().iter().map(|summary| format!("{}/", summary.session)).collect();
        let owner = account.identity().map_or_else(Arc::default, |who| owner_key(&who).into());
        self.change(backend, |searches| {
            searches.owner = owner;
            searches.list.retain(|search| {
                search.owner.is_empty() || sessions.iter().any(|session| search.owner.starts_with(session.as_str()))
            });
        });
    }

    pub fn add(&self, query: &str, backend: &Backend) {
        let query = query.trim();
        if query.is_empty() || query.len() > MAX_LENGTH {
            return;
        }
        let who = backend.youtube.account().identity();
        let mut must_ask = false;
        self.change(backend, |searches| {
            let owner = searches.owner.clone();
            let said = searches.keeps.get(&owner).filter(|(_, at)| at.elapsed() < TRUSTED);
            let keeps = if owner.is_empty() { Some(true) } else { said.map(|(keeps, _)| *keeps) };
            if keeps == Some(false) {
                return;
            }
            must_ask = keeps.is_none() && searches.checks.insert(owner.clone());
            searches.list.retain(|search| search.owner != owner || !is_same(&search.text, query));
            let extra = (searches.list.len() + 1).saturating_sub(MAX_KEPT);
            searches.list.drain(..extra);
            searches.list.push(Search { owner, text: query.to_owned().into(), is_waiting: keeps.is_none() });
        });
        if let Some(who) = who.filter(|_| must_ask) {
            let (this, youtube, answers) = (self.clone(), backend.youtube.clone(), backend.clone());
            backend.forget(async move {
                let history = youtube.history(&who).await;
                this.0.searches.lock().checks.remove(owner_key(&who).as_str());
                this.learn(&who, &history.context("asking whether the history is paused")?.tools, &answers);
                Ok(())
            });
        }
    }

    // What YouTube offers beside the history says whether it's paused.
    pub fn learn(&self, who: &Identity, tools: &HistoryTools, backend: &Backend) {
        let switches = || tools.switches.iter().filter(|switch| switch.action != HistoryAction::Clear);
        let own = switches().find(|switch| switch.is_about_searches);
        let Some(switch) = own.or_else(|| switches().next()) else { return };
        let keeps = switch.action == HistoryAction::Pause;
        let owner: Arc<str> = owner_key(who).into();
        self.change(backend, |searches| {
            searches.list.retain(|search| keeps || search.owner != owner || !search.is_waiting);
            for search in searches.list.iter_mut().filter(|search| search.owner == owner) {
                search.is_waiting = false;
            }
            searches.keeps.insert(owner, (keeps, Instant::now()));
        });
    }

    pub fn remove(&self, text: &str, backend: &Backend) {
        self.change(backend, |searches| {
            let owner = searches.owner.clone();
            searches.list.retain(|search| search.owner != owner || search.text != text);
        });
    }

    // Only those of whoever is signed in.
    pub fn clear_own(&self, backend: &Backend) {
        self.change(backend, |searches| {
            let owner = searches.owner.clone();
            searches.list.retain(|search| search.owner != owner);
        });
    }

    // The newest first. With a text, those with a word that starts like it.
    pub fn like(&self, typed: &str) -> Vec<SharedString> {
        let typed = typed.to_lowercase();
        let searches = self.0.searches.lock();
        let own = searches.list.iter().rev().filter(|search| search.owner == searches.owner);
        let fits = |text: &str| {
            let text = text.to_lowercase();
            text != typed && (text.starts_with(&typed) || text.contains(&format!(" {typed}")))
        };
        let shown = if typed.is_empty() { SHOWN } else { SHOWN_MATCHES };
        own.filter(|search| typed.is_empty() || fits(&search.text))
            .take(shown)
            .map(|search| search.text.clone())
            .collect()
    }

    fn change(&self, backend: &Backend, change: impl FnOnce(&mut Searches)) {
        let mut searches = self.0.searches.lock();
        let before = searches.saved();
        change(&mut searches);
        if searches.saved() == before {
            return;
        }
        drop(searches);
        let kept = self.0.clone();
        backend.finish(async move { spawn_blocking(move || kept.write()).await? });
    }
}

impl Searches {
    fn saved(&self) -> Vec<(Arc<str>, SharedString)> {
        let saved = self.list.iter().filter(|search| !search.is_waiting);
        saved.map(|search| (search.owner.clone(), search.text.clone())).collect()
    }
}

impl Kept {
    fn write(&self) -> anyhow::Result<()> {
        let _turn = self.file.lock();
        let list: Vec<_> = self.searches.lock().list.iter().filter(|search| !search.is_waiting).cloned().collect();
        write_file(&self.path, &list).context("saving the past searches")
    }
}

fn is_same(one: &str, other: &str) -> bool {
    one.to_lowercase() == other.to_lowercase()
}
