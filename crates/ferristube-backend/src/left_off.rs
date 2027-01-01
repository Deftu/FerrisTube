use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use ferristube_account::Identity;
use ferristube_innertube::Player;
use gpui::{App, BackgroundExecutor, Global};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use tokio::task::spawn_blocking;

use crate::backend::Backend;
use crate::files::replace_file;

const FILE: &str = "left-off.json";
const MAX_KEPT: usize = 500;
// Closer to the start or the end, it's better to begin again. In seconds.
const FROM: f64 = 5.0;
const LEAST_LEFT: f64 = 10.0;
const LEAST_SHARE_LEFT: f64 = 0.03;
// Only the page says whether a video is music, and it loads at the same time.
const PAGE_PATIENCE: Duration = Duration::from_millis(500);
const CHECK: Duration = Duration::from_millis(20);

// How far each video was watched, for the next time it's opened. YouTube only knows it for an account.
#[derive(Clone)]
pub struct LeftOff(Arc<Kept>);

struct Kept {
    path: PathBuf,
    points: Mutex<Points>,
    // One write after the other.
    file: Mutex<()>,
}

#[derive(Default)]
struct Points {
    // Whoever is signed in, or nothing. The places of others don't count.
    owner: Arc<str>,
    // The newest last.
    list: Vec<Point>,
    // Watched since the app started, so nothing knows better than this.
    fresh: HashSet<(Arc<str>, String)>,
    // What the card said that was clicked last. It's only as exact as its red line.
    hint: Option<(String, f64)>,
    // Whether videos are music, for those that somebody opened or that their card said it of.
    kinds: HashMap<String, bool>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Point {
    #[serde(default)]
    owner: Arc<str>,
    video_id: String,
    position: f64,
    // Nothing if nobody knew it yet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    is_music: Option<bool>,
}

impl Global for LeftOff {}

impl LeftOff {
    // Its file is beside the app's settings.
    pub fn beside(settings: &Path, cx: &mut App) -> Self {
        if let Some(known) = cx.try_global::<Self>() {
            return known.clone();
        }
        let path = settings.with_file_name(FILE);
        let points = Points { list: read(&path), ..Points::default() };
        let this = Self(Arc::new(Kept { path, points: Mutex::new(points), file: Mutex::default() }));
        this.follow_account(cx.global::<Backend>());
        cx.set_global(this.clone());
        this
    }

    // For when someone else is signed in, or nobody. What belongs to an account that is gone goes with it.
    pub fn follow_account(&self, backend: &Backend) {
        let account = backend.youtube.account();
        let sessions: Vec<_> = account.summaries().iter().map(|summary| format!("{}/", summary.session)).collect();
        let mut points = self.0.points.lock();
        points.owner = account.identity().map_or_else(Arc::default, |who| owner_key(&who).into());
        points.hint = None;
        let count = points.list.len();
        points.list.retain(|point| {
            point.owner.is_empty() || sessions.iter().any(|session| point.owner.starts_with(session.as_str()))
        });
        if points.list.len() != count {
            drop(points);
            self.write(backend);
        }
    }

    // To hand to `keep`, as someone else can sign in while a video plays.
    pub fn owner(&self) -> Arc<str> {
        self.0.points.lock().owner.clone()
    }

    // The place to start from, or 0. `account` is what YouTube has for the person who is signed in.
    pub fn start(&self, video_id: &str, duration: f64, account: Option<f64>) -> f64 {
        let points = self.0.points.lock();
        let own = || points.own(video_id).map(|point| point.position);
        let hint = || points.hint.as_ref().filter(|(id, _)| id == video_id).map(|(_, position)| *position);
        let is_fresh = points.fresh.contains(&(points.owner.clone(), video_id.to_owned()));
        let position = if is_fresh { own() } else { account.or_else(own).or_else(hint) };
        position.filter(|position| is_worth_it(*position, duration)).unwrap_or(0.0)
    }

    // Nothing until somebody has said it.
    pub fn is_music(&self, video_id: &str) -> Option<bool> {
        self.0.points.lock().is_music(video_id)
    }

    // One sign is enough, so what is music stays music. `keep` writes it down with the video's place.
    pub fn learn(&self, video_id: &str, is_music: bool) {
        let mut points = self.0.points.lock();
        if points.is_music(video_id) == Some(true) {
            return;
        }
        if points.kinds.len() >= MAX_KEPT {
            points.kinds.clear();
        }
        points.kinds.insert(video_id.to_owned(), is_music);
    }

    // Before a video starts that only goes on from its place if it isn't music. It waits for the page, but never if
    // the video starts at the beginning anyway. If the page comes too late, the video goes on as if it weren't music
    // rather than jump back while it plays, and the answer counts the next time.
    pub fn settle(&self, player: &Player, executor: BackgroundExecutor) -> impl Future<Output = ()> + use<> {
        let video_id = player.video_id.clone();
        if player.is_music {
            self.learn(&video_id, true);
        }
        let has_place = player.live.is_none() && self.start(&video_id, player.duration, player.left_at) > 0.0;
        let this = self.clone();
        async move {
            let started = Instant::now();
            while has_place && this.is_music(&video_id).is_none() && started.elapsed() < PAGE_PATIENCE {
                executor.timer(CHECK).await;
            }
        }
    }

    pub fn knows(&self, video_id: &str) -> bool {
        self.0.points.lock().own(video_id).is_some()
    }

    pub fn hint(&self, video_id: &str, position: f64) {
        self.0.points.lock().hint = Some((video_id.to_owned(), position));
    }

    pub fn keep(&self, owner: &Arc<str>, video_id: &str, position: f64, duration: f64, backend: &Backend) {
        let mut points = self.0.points.lock();
        let is_music = points.is_music(video_id);
        points.list.retain(|point| point.video_id != video_id || point.owner != *owner);
        if is_worth_it(position, duration) {
            let (owner, video_id) = (owner.clone(), video_id.to_owned());
            points.list.push(Point { owner, video_id, position: position.round(), is_music });
        }
        let extra = points.list.len().saturating_sub(MAX_KEPT);
        points.list.drain(..extra);
        let Points { list, fresh, .. } = &mut *points;
        let watched = (owner.clone(), video_id.to_owned());
        // The ones that were watched to their end are in no list, so they go first.
        if fresh.len() >= MAX_KEPT && !fresh.contains(&watched) {
            let unfinished: HashSet<_> = list.iter().map(|point| (&*point.owner, &*point.video_id)).collect();
            fresh.retain(|(owner, id)| unfinished.contains(&(&**owner, &**id)));
        }
        fresh.insert(watched);
        drop(points);
        self.write(backend);
    }

    pub fn clear(&self, backend: &Backend) {
        self.forget(backend, |_, _| true);
    }

    // Only those of whoever is signed in.
    pub fn clear_own(&self, backend: &Backend) {
        self.forget(backend, |points, owner| points == owner);
    }

    fn forget(&self, backend: &Backend, is_meant: fn(&str, &str) -> bool) {
        let mut points = self.0.points.lock();
        let (count, owner) = (points.list.len(), points.owner.clone());
        points.list.retain(|point| !is_meant(&point.owner, &owner));
        points.fresh.retain(|(of, _)| !is_meant(of, &owner));
        points.hint = None;
        if points.list.len() != count {
            drop(points);
            self.write(backend);
        }
    }

    fn write(&self, backend: &Backend) {
        let kept = self.0.clone();
        backend.finish(async move { spawn_blocking(move || kept.write()).await? });
    }
}

impl Points {
    // Whose place it is doesn't matter.
    fn is_music(&self, video_id: &str) -> Option<bool> {
        let kept = || self.list.iter().filter(|point| point.video_id == video_id).find_map(|point| point.is_music);
        self.kinds.get(video_id).copied().or_else(kept)
    }

    fn own(&self, video_id: &str) -> Option<&Point> {
        self.list.iter().rev().find(|point| point.video_id == video_id && point.owner == self.owner)
    }
}

impl Kept {
    fn write(&self) -> Result<()> {
        let _turn = self.file.lock();
        let text = serde_json::to_vec(&self.points.lock().list)?;
        replace_file(&self.path, &text).context("saving where videos were left")
    }
}

pub fn owner_key(who: &Identity) -> String {
    let profile = who.profile.as_ref();
    let index = profile.map_or("", |profile| &profile.index);
    let page = profile.and_then(|profile| profile.page.as_deref()).unwrap_or_default();
    format!("{}/{index}/{page}", who.session)
}

fn read(path: &Path) -> Vec<Point> {
    let Ok(text) = fs::read(path) else { return Vec::new() };
    serde_json::from_slice(&text).unwrap_or_else(|error| {
        log::warn!("the places where videos were left can't be read: {error}");
        Vec::new()
    })
}

fn is_worth_it(position: f64, duration: f64) -> bool {
    let left = duration - position;
    position >= FROM && duration > 0.0 && left >= LEAST_LEFT.max(duration * LEAST_SHARE_LEFT)
}
