mod export;
mod order;
mod saved;
mod total;
mod viewers;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

use ferristube_downloads::{
    Choice, Disk, Downloads, Item, Pace, PlaylistInfo, Problem, ProblemKind, Request, Setup, Snapshot, State, VideoId,
};
use gpui::prelude::*;
use gpui::{App, Context, Entity, EventEmitter, Global, SharedString, Task};
use jiff::Timestamp;
use jiff::tz::TimeZone;

pub use self::export::Export;
pub use self::order::{ListOrder, PlaylistOrder, VideoOrder};
pub use self::saved::{NOTICE, SavedDownloads, qualities, quality_name};
pub use self::total::{RoundDone, Total};
use self::viewers::Viewers;
use crate::backend::Backend;
use crate::extensions::Extensions;
use crate::icons::Icon;
use crate::settings::{Folders, Settings};

struct Shared {
    list: Entity<DownloadList>,
    total: Entity<Total>,
}

impl Global for Shared {}

// Something to tell the person.
pub struct Told(pub SharedString);

// The app's one list of downloads.
pub struct DownloadList {
    backend: Backend,
    downloads: Downloads,
    viewers: Arc<Viewers>,
    disk: Disk,
    folder: PathBuf,
    snapshot: Arc<Snapshot>,
    places: HashMap<VideoId, usize>,
    exports: HashMap<VideoId, Export>,
    // YouTube is asked about these again, because the person wanted it.
    updating: HashSet<VideoId>,
    export_folder: Option<PathBuf>,
    follow: Task<()>,
}

impl EventEmitter<Told> for DownloadList {}

impl DownloadList {
    pub fn start(disk: Disk, cx: &mut App) {
        let folder = Self::chosen_folder(cx);
        let list = cx.new(|cx| {
            let backend = cx.global::<Backend>().clone();
            let viewers = Viewers::new(cx.global::<Extensions>().active().tools.clone());
            cx.observe_global::<Extensions>(|this: &mut Self, cx| {
                this.viewers.set(cx.global::<Extensions>().active().tools.clone());
            })
            .detach();
            let downloads = open(&backend, folder.clone(), disk.clone(), viewers.clone());
            let follow = Self::follow(&downloads, cx);
            Self {
                backend,
                downloads,
                viewers,
                disk,
                folder,
                snapshot: Arc::default(),
                places: HashMap::new(),
                exports: HashMap::new(),
                updating: HashSet::new(),
                export_folder: None,
                follow,
            }
        });
        let total = cx.new(|cx| Total::new(&list, cx));
        cx.set_global(Shared { list, total });
        cx.on_app_quit(|cx| {
            Self::of(cx).update(cx, |this, _| this.close());
            async {}
        })
        .detach();
    }

    pub fn of(cx: &App) -> Entity<Self> {
        cx.global::<Shared>().list.clone()
    }

    fn chosen_folder(cx: &App) -> PathBuf {
        let chosen = cx.global::<Settings>().downloads.folder.clone();
        chosen.unwrap_or_else(|| cx.global::<Folders>().downloads.clone())
    }

    fn follow(downloads: &Downloads, cx: &Context<Self>) -> Task<()> {
        let mut changes = downloads.changes();
        cx.spawn(async move |this, cx| {
            while changes.changed().await.is_ok() {
                let snapshot = changes.borrow_and_update().clone();
                if this.update(cx, |this, cx| this.show(snapshot, cx)).is_err() {
                    break;
                }
            }
        })
    }

    fn show(&mut self, snapshot: Arc<Snapshot>, cx: &mut Context<Self>) {
        self.places = snapshot.items.iter().enumerate().map(|(place, item)| (item.id, place)).collect();
        self.snapshot = snapshot;
        cx.notify();
    }

    // The app waits for this, but not with its window open.
    fn close(&self) {
        self.exports.values().for_each(Export::cancel);
        let closed = self.downloads.close();
        self.backend.finish(async move { Ok(closed.await?) });
    }

    pub fn folder(&self) -> &PathBuf {
        &self.folder
    }

    // What was downloaded before stays in the old folder. Without a folder, it's the usual one.
    pub fn change_folder(&mut self, folder: Option<PathBuf>, cx: &mut Context<Self>) {
        cx.global_mut::<Settings>().downloads.folder = folder;
        cx.global::<Settings>().save(cx);
        let folder = Self::chosen_folder(cx);
        if folder == self.folder {
            return;
        }
        self.close();
        self.exports.clear();
        self.updating.clear();
        self.downloads = open(&self.backend, folder.clone(), self.disk.clone(), self.viewers.clone());
        self.folder = folder;
        self.snapshot = Arc::default();
        self.places.clear();
        self.follow = Self::follow(&self.downloads, cx);
        cx.notify();
    }

    pub fn snapshot(&self) -> &Arc<Snapshot> {
        &self.snapshot
    }

    pub fn downloads(&self) -> &Downloads {
        &self.downloads
    }

    pub fn item(&self, id: VideoId) -> Option<&Arc<Item>> {
        self.snapshot.items.get(*self.places.get(&id)?)
    }

    pub fn find(&self, video_id: &str) -> Option<&Arc<Item>> {
        self.item(video_id.parse().ok()?)
    }

    pub fn is_downloaded(&self, video_id: &str) -> bool {
        self.find(video_id).is_some_and(|item| matches!(item.state, State::Finished(_)))
    }

    // What a button for the video says.
    pub fn label(&self, video_id: &str) -> (Icon, SharedString) {
        let Some(item) = self.find(video_id) else { return (Icon::Download, "Download".into()) };
        match &item.state {
            State::Finished(_) => (Icon::DownloadDone, "Downloaded".into()),
            State::Waiting => (Icon::Download, "Waiting".into()),
            State::Paused(_) => (Icon::Pause, "Paused".into()),
            State::Failed(_) => (Icon::Download, "Download".into()),
            State::Downloading { .. } => (Icon::Download, format!("{}%", percent(item)).into()),
        }
    }

    pub fn menu_label(&self, video_id: &str) -> (Icon, SharedString) {
        let (icon, label) = self.label(video_id);
        (icon, if label.ends_with('%') { format!("Downloading ({label})").into() } else { label })
    }

    // Whether a click on that button asks for a download, or else shows the one there is.
    pub fn can_order(&self, video_id: &str) -> bool {
        self.find(video_id).is_none_or(|item| matches!(item.state, State::Failed(_)))
    }

    // `playlist` is the one they were chosen from.
    pub fn add(
        &mut self,
        orders: impl IntoIterator<Item = VideoOrder>,
        choice: &Choice,
        playlist: Option<&PlaylistInfo>,
        cx: &mut Context<Self>,
    ) {
        let wants_comments = cx.global::<Settings>().downloads.has_comments;
        let mut requests = Vec::new();
        for order in orders {
            match order.video_id.parse() {
                Ok(id) => requests.push(Request {
                    id,
                    choice: choice.clone(),
                    title: order.title.to_string(),
                    channel: order.channel.to_string(),
                    playlist: playlist.cloned(),
                    wants_comments,
                    has_agreed: cx.global::<Backend>().youtube.has_agreed_to_warning(&order.video_id),
                }),
                Err(problem) => self.tell(&problem, cx),
            }
        }
        self.watch(self.downloads.add_all(requests), cx);
    }

    pub fn pause(&mut self, id: VideoId, cx: &mut Context<Self>) {
        self.watch(self.downloads.pause(id), cx);
    }

    pub fn resume(&mut self, id: VideoId, cx: &mut Context<Self>) {
        self.watch(self.downloads.resume(id), cx);
    }

    pub fn pause_all(&mut self, cx: &mut Context<Self>) {
        let snapshot = self.snapshot.clone();
        let all = |is_running: bool| {
            snapshot.items.iter().filter(move |item| match item.state {
                State::Waiting => !is_running,
                State::Downloading { .. } => is_running,
                _ => false,
            })
        };
        // The running one goes last, or the next one would start meanwhile.
        for item in all(false).chain(all(true)) {
            self.pause(item.id, cx);
        }
    }

    pub fn resume_all(&mut self, cx: &mut Context<Self>) {
        let snapshot = self.snapshot.clone();
        for item in snapshot.items.iter().filter(|item| can_resume(item)) {
            self.resume(item.id, cx);
        }
    }

    // What downloads may still fill. Nothing if the drive doesn't say.
    pub fn free_space(&self, cx: &App) -> Task<Option<u64>> {
        let (disk, folder) = (self.disk.clone(), self.folder.clone());
        cx.background_spawn(async move {
            // The folder itself is only made for the first download.
            let free = folder.ancestors().find_map(|folder| (disk.free)(folder).ok())?;
            Some(free.saturating_sub(disk.kept_free))
        })
    }

    pub fn cancel(&mut self, id: VideoId, cx: &mut Context<Self>) {
        self.watch(self.downloads.cancel(id), cx);
    }

    pub fn remove(&mut self, id: VideoId, cx: &mut Context<Self>) {
        let Some(export) = self.exports.remove(&id) else { return self.watch(self.downloads.remove(id), cx) };
        cx.spawn(async move |this, cx| {
            export.ended().await;
            let _ = this.update(cx, |this, cx| this.watch(this.downloads.remove(id), cx));
        })
        .detach();
    }

    pub fn is_updating(&self, id: VideoId) -> bool {
        self.updating.contains(&id)
    }

    pub fn update_details(&mut self, id: VideoId, cx: &mut Context<Self>) {
        if !self.updating.insert(id) {
            return;
        }
        let updated = self.downloads.update_details(id, cx.global::<Settings>().downloads.has_comments);
        cx.spawn(async move |this, cx| {
            let updated = updated.await;
            let _ = this.update(cx, |this, cx| {
                this.updating.remove(&id);
                match updated {
                    Ok(()) => cx.emit(Told("Details updated".into())),
                    Err(problem) => this.tell(&problem, cx),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub fn move_before(&mut self, id: VideoId, before: Option<VideoId>, cx: &mut Context<Self>) {
        // The answer takes until the next snapshot, and the row was let go where it belongs.
        if let Some(moved) = self.item(id).cloned() {
            let mut snapshot = Snapshot::clone(&self.snapshot);
            snapshot.items.retain(|item| item.id != id);
            let at = snapshot.items.iter().position(|item| Some(item.id) == before);
            snapshot.items.insert(at.unwrap_or(snapshot.items.len()), moved);
            self.show(Arc::new(snapshot), cx);
        }
        self.watch(self.downloads.move_before(id, before), cx);
    }

    fn watch(&self, work: impl Future<Output = Result<(), Problem>> + 'static, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            if let Err(problem) = work.await {
                let _ = this.update(cx, |this, cx| this.tell(&problem, cx));
            }
        })
        .detach();
    }

    fn tell(&self, problem: &Problem, cx: &mut Context<Self>) {
        if !matches!(problem.kind, ProblemKind::Closed | ProblemKind::Cancelled) {
            cx.emit(Told(problem.message.clone().into()));
        }
    }
}

fn open(backend: &Backend, root: PathBuf, disk: Disk, viewers: Arc<Viewers>) -> Downloads {
    Downloads::open(Setup {
        root,
        runtime: backend.runtime.clone(),
        client: backend.youtube.client().clone(),
        site: Arc::new(backend.youtube.clone()),
        community: viewers,
        disk,
        pace: Pace::default(),
    })
}

// Also what only the connection has stopped, which can be the whole list.
pub fn can_resume(item: &Item) -> bool {
    match &item.state {
        State::Paused(_) => true,
        State::Failed(problem) => problem.kind == ProblemKind::Network,
        _ => false,
    }
}

// Nothing until the size is known.
pub fn fraction(item: &Item) -> Option<f32> {
    let size = item.size.filter(|size| *size > 0)?;
    Some((item.saved as f64 / size as f64).min(1.0) as f32)
}

// Never 100 before it's done.
pub fn percent(item: &Item) -> u32 {
    fraction(item).map_or(0, |fraction| ((fraction * 100.0) as u32).min(99))
}

// For a video whose title YouTube hasn't told yet.
pub const UNTITLED: &str = "Untitled video";

// `is_better` is whether to take the one of other viewers.
pub fn title(item: &Item, is_better: bool) -> String {
    match item.info.better_title.as_ref().filter(|_| is_better) {
        _ if item.title.is_empty() => UNTITLED.to_owned(),
        Some(better) => better.clone(),
        None => item.title.clone(),
    }
}

// About one that finished at `at`.
pub fn saved_facts(item: &Item, at: Timestamp) -> String {
    let quality = item.quality.as_deref().unwrap_or("Audio only");
    let date = at.to_zoned_datetime(TimeZone::system()).strftime("%b %-d, %Y");
    format!("{quality} • {} • {date}", megabytes(item.saved))
}

pub fn length(seconds: f64) -> SharedString {
    let seconds = seconds.max(0.0) as u64;
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 { format!("{hours}:{minutes:02}:{seconds:02}") } else { format!("{minutes}:{seconds:02}") }.into()
}

pub fn megabytes(bytes: u64) -> String {
    const MEGABYTE: f64 = 1024.0 * 1024.0;
    let size = bytes as f64 / MEGABYTE;
    match size {
        _ if size >= 1024.0 => format!("{:.1} GB", size / 1024.0),
        _ if size >= 10.0 => format!("{size:.0} MB"),
        _ => format!("{size:.1} MB"),
    }
}
