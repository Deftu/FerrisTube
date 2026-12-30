use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;
use std::{fs, mem};

use anyhow::Result;
use ferristube_backend::{read_file, write_file};
use ferristube_innertube::WatchedChannels;
use gpui::{App, Context, Task};
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use super::channels::Channels;
use super::cleaner::Cleaner;
use super::receipt::Owner;
use super::store::{is_fresh, now};
use crate::settings::Folders;

const PAUSE: Duration = Duration::from_millis(600);
const MAX_PAGES: usize = 300;

// When the person last watched each channel, as far back as their history has been read.
#[derive(Default)]
pub struct History {
    // Without a day if YouTube's words for it weren't understood.
    seen: HashMap<String, Option<Date>>,
    pub until: Option<Date>,
    next: Option<String>,
    pub is_whole: bool,
    checked: Option<i64>,
    is_read: bool,
    pub has_failed: bool,
    check: Option<Task<()>>,
}

#[derive(Default, Serialize, Deserialize)]
struct Saved {
    owner: Option<Owner>,
    checked: i64,
    seen: HashMap<String, Option<String>>,
    until: Option<String>,
    next: Option<String>,
    is_whole: bool,
}

impl History {
    pub fn get(&self, id: &str) -> Option<Option<Date>> {
        self.seen.get(id).copied()
    }

    pub fn is_running(&self) -> bool {
        self.check.is_some()
    }

    fn add(&mut self, page: WatchedChannels) {
        for (id, day) in page.channels {
            self.seen.entry(id).or_insert(day);
        }
        self.until = page.until.or(self.until);
        self.is_whole = page.next.is_none();
        self.next = page.next;
    }

    fn save(&self, owner: Option<Owner>) -> Option<Saved> {
        Some(Saved {
            owner: Some(owner?),
            checked: self.checked?,
            seen: self.seen.iter().map(|(id, day)| (id.clone(), day.map(|day| day.to_string()))).collect(),
            until: self.until.map(|day| day.to_string()),
            next: self.next.clone(),
            is_whole: self.is_whole,
        })
    }

    fn restore(&mut self, saved: Saved) {
        let day = |text: Option<String>| text.and_then(|text| text.parse().ok());
        self.seen = saved.seen.into_iter().map(|(id, text)| (id, day(text))).collect();
        self.until = day(saved.until);
        self.next = saved.next;
        self.is_whole = saved.is_whole;
        self.checked = Some(saved.checked);
    }

    fn write(this: &Cleaner<Channels>, cx: &App) {
        let owner = Owner::current(this.backend.youtube.account());
        let Some(saved) = this.kind.history.save(owner) else { return };
        let path = path(cx);
        this.backend.finish(this.backend.run_blocking(move || write_file(&path, &saved)));
    }

    pub fn delete(cx: &App) {
        let path = path(cx);
        if path.is_file()
            && let Err(error) = fs::remove_file(path)
        {
            log::warn!("couldn't delete what was read of the history: {error}");
        }
    }

    pub fn stop(this: &mut Cleaner<Channels>, cx: &App) {
        if this.kind.history.check.take().is_some() {
            Self::write(this, cx);
        }
    }

    // Reads on until every channel was seen, or there is no more.
    pub fn start(this: &mut Cleaner<Channels>, cx: &mut Context<Cleaner<Channels>>) {
        let Some(who) = this.who.clone().filter(|_| !this.kind.history.is_running()) else { return };
        // Where it stopped may not work a second time, so it starts at the top again.
        if mem::take(&mut this.kind.history.has_failed) {
            this.kind.history.next = None;
        }
        let (backend, path) = (this.backend.clone(), path(cx));
        let owner = Owner::current(backend.youtube.account());
        this.kind.history.check = Some(cx.spawn(async move |this, cx| {
            let Ok(is_read) = this.read_with(cx, |this, _| this.kind.history.is_read) else { return };
            if !is_read {
                let saved = backend.run_blocking(move || read_file::<Saved>(&path)).await.unwrap_or_else(|error| {
                    log::warn!("what was read of the history is damaged: {error:#}");
                    Saved::default()
                });
                let is_same = saved.owner.as_ref().zip(owner.as_ref()).is_some_and(|(one, other)| one.is(other));
                let is_there = this.update(cx, |this, cx| {
                    this.kind.history.is_read = true;
                    if is_same && is_fresh(saved.checked) {
                        this.kind.history.restore(saved);
                    }
                    Channels::describe(this, cx);
                });
                if is_there.is_err() {
                    return;
                }
            }
            let mut has_failed = false;
            for _ in 0..MAX_PAGES {
                let last = this.read_with(cx, |this, _| {
                    let history = &this.kind.history;
                    let is_done = history.is_whole
                        || this.table.lines.iter().all(|line| history.seen.contains_key(line.row.id.as_ref()));
                    (!is_done).then(|| (history.next.clone(), history.until))
                });
                let Ok(Some((next, until))) = last else { break };
                let (youtube, who) = (backend.youtube.clone(), who.clone());
                let page: Result<_> =
                    backend
                        .run(async move {
                            youtube.watched_channels(&who, next.as_deref().map(|token| (token, until))).await
                        })
                        .await;
                let page = match page {
                    Ok(page) => page,
                    Err(error) => {
                        log::warn!("reading the history stopped: {error:#}");
                        has_failed = true;
                        break;
                    }
                };
                let is_there = this.update(cx, |this, cx| {
                    this.kind.history.checked.get_or_insert_with(now);
                    this.kind.history.add(page);
                    Channels::describe(this, cx);
                });
                if is_there.is_err() {
                    return;
                }
                cx.background_executor().timer(PAUSE).await;
            }
            let _ = this.update(cx, |this, cx| {
                this.kind.history.check = None;
                this.kind.history.has_failed = has_failed;
                Self::write(this, cx);
                Channels::describe(this, cx);
            });
        }));
        this.kind.describe_status();
        cx.notify();
    }
}

fn path(cx: &App) -> PathBuf {
    cx.global::<Folders>().cache.join("watched-channels.json")
}
