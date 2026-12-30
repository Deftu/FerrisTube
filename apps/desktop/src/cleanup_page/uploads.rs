use std::collections::HashMap;
use std::mem;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use ferristube_backend::{read_file, write_file};
use ferristube_innertube::LastUpload;
use futures::{FutureExt, StreamExt, stream};
use gpui::{App, Context, Task};
use serde::{Deserialize, Serialize};

use super::channels::Channels;
use super::cleaner::Cleaner;
use super::store::{is_fresh, now};
use crate::settings::Folders;

// Every channel has its own feed, so this asks slowly, a few at a time.
const AT_ONCE: usize = 3;
const PAUSE: Duration = Duration::from_millis(150);
// So many feeds in a row that YouTube has trouble with aren't a coincidence.
const MAX_SILENT: usize = 3;
// Sorting again for each answer would make the rows jump all the time.
const SORT_EVERY: Duration = Duration::from_secs(1);

// When each channel last uploaded something, as far as it's known.
#[derive(Default)]
pub struct Uploads {
    known: HashMap<String, Known>,
    is_read: bool,
    pub has_failed: bool,
    check: Option<Task<()>>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Known {
    checked: i64,
    last: Saved,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Saved {
    On(String),
    Never,
    NoFeed,
}

impl Uploads {
    pub fn get(&self, id: &str) -> Option<LastUpload> {
        Some(match &self.known.get(id)?.last {
            Saved::On(date) => LastUpload::On(date.parse().ok()?),
            Saved::Never => LastUpload::Never,
            Saved::NoFeed => LastUpload::NoFeed,
        })
    }

    pub fn is_running(&self) -> bool {
        self.check.is_some()
    }

    fn set(&mut self, id: String, last: LastUpload) {
        let last = match last {
            LastUpload::On(date) => Saved::On(date.to_string()),
            LastUpload::Never => Saved::Never,
            LastUpload::NoFeed | LastUpload::NoAnswer => Saved::NoFeed,
        };
        self.known.insert(id, Known { checked: now(), last });
    }

    pub fn stop(this: &mut Cleaner<Channels>, cx: &App) {
        if this.kind.uploads.check.take().is_some() {
            Self::save(this, cx);
        }
    }

    fn save(this: &Cleaner<Channels>, cx: &App) {
        let (known, path) = (this.kind.uploads.known.clone(), path(cx));
        this.backend.finish(this.backend.run_blocking(move || write_file(&path, &known)));
    }

    pub fn start(this: &mut Cleaner<Channels>, cx: &mut Context<Cleaner<Channels>>) {
        if this.kind.uploads.is_running() {
            return;
        }
        this.kind.uploads.has_failed = false;
        let (backend, path) = (this.backend.clone(), path(cx));
        this.kind.uploads.check = Some(cx.spawn(async move |this, cx| {
            let Ok(is_read) = this.read_with(cx, |this, _| this.kind.uploads.is_read) else { return };
            if !is_read {
                let known = backend.run_blocking(move || read_file::<HashMap<String, Known>>(&path)).await;
                let known = known.unwrap_or_else(|error| {
                    log::warn!("the saved upload dates are damaged: {error:#}");
                    HashMap::new()
                });
                let is_there = this.update(cx, |this, cx| {
                    this.kind.uploads.is_read = true;
                    this.kind.uploads.known.extend(known.into_iter().filter(|(_, known)| is_fresh(known.checked)));
                    Channels::describe(this, cx);
                });
                if is_there.is_err() {
                    return;
                }
            }
            let missing = this.read_with(cx, |this, _| {
                let ids = this.table.lines.iter().map(|line| line.row.id.as_ref());
                ids.filter(|id| !this.kind.uploads.known.contains_key(*id)).map(str::to_owned).collect::<Vec<_>>()
            });
            let Ok(missing) = missing else { return };
            let mut answers = stream::iter(missing)
                .map(|id| {
                    let youtube = backend.youtube.clone();
                    backend.run(async move { Ok((youtube.last_upload(&id).await?, id)) }).boxed()
                })
                .buffer_unordered(AT_ONCE);
            let (mut silent, mut sorted, mut has_failed) = (Vec::new(), Instant::now(), false);
            while let Some(answer) = answers.next().await {
                let (last, id) = match answer {
                    Ok(answer) => answer,
                    Err(error) => {
                        log::warn!("checking the last uploads stopped: {error:#}");
                        has_failed = true;
                        break;
                    }
                };
                if last == LastUpload::NoAnswer {
                    silent.push(id);
                    if silent.len() == MAX_SILENT {
                        has_failed = true;
                        break;
                    }
                    cx.background_executor().timer(PAUSE).await;
                    continue;
                }
                // Others have an answer, so it's those channels and not YouTube.
                let unknown = mem::take(&mut silent);
                let is_due = sorted.elapsed() >= SORT_EVERY;
                if is_due {
                    sorted = Instant::now();
                }
                let is_there = this.update(cx, |this, cx| {
                    this.kind.uploads.set(id, last);
                    unknown.into_iter().for_each(|id| this.kind.uploads.set(id, LastUpload::NoAnswer));
                    if is_due {
                        Channels::describe(this, cx);
                    }
                });
                if is_there.is_err() {
                    return;
                }
                cx.background_executor().timer(PAUSE).await;
            }
            let _ = this.update(cx, |this, cx| {
                this.kind.uploads.check = None;
                this.kind.uploads.has_failed = has_failed;
                Self::save(this, cx);
                Channels::describe(this, cx);
            });
        }));
        this.kind.describe_status();
        cx.notify();
    }
}

fn path(cx: &App) -> PathBuf {
    cx.global::<Folders>().cache.join("last-uploads.json")
}
