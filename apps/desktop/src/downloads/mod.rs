mod export;
mod order;
mod total;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

use ferristube_backend::downloads::{KnownDownloads, Viewers};
use ferristube_downloads::{
    Choice, Disk, Downloads, Item, Pace, PlaylistInfo, Problem, ProblemKind, Request, Setup, Snapshot, VideoId,
};
use ferristube_ui::downloads::{label, menu_label};
use gpui::prelude::*;
use gpui::{App, Context, Entity, EventEmitter, Global, SharedString, Task};

pub use self::export::Export;
pub use self::order::{ListOrder, PlaylistOrder, VideoOrder};
pub use self::total::{RoundDone, Total};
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
    known: KnownDownloads,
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
                known: KnownDownloads::default(),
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
        self.known.show(snapshot);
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
        cx.global_mut::<Settings>().downloads.change_folder(folder);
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
        self.known = KnownDownloads::default();
        self.follow = Self::follow(&self.downloads, cx);
        cx.notify();
    }

    pub fn snapshot(&self) -> &Arc<Snapshot> {
        self.known.snapshot()
    }

    pub fn downloads(&self) -> &Downloads {
        &self.downloads
    }

    pub fn item(&self, id: VideoId) -> Option<&Arc<Item>> {
        self.known.item(id)
    }

    pub fn find(&self, video_id: &str) -> Option<&Arc<Item>> {
        self.known.find(video_id)
    }

    pub fn is_downloaded(&self, video_id: &str) -> bool {
        self.known.is_downloaded(video_id)
    }

    // What a button for the video says.
    pub fn label(&self, video_id: &str) -> (Icon, SharedString) {
        label(self.find(video_id).map(AsRef::as_ref))
    }

    pub fn menu_label(&self, video_id: &str) -> (Icon, SharedString) {
        menu_label(self.find(video_id).map(AsRef::as_ref))
    }

    // Whether a click on that button asks for a download, or else shows the one there is.
    pub fn can_order(&self, video_id: &str) -> bool {
        self.known.can_order(video_id)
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
        for id in self.known.to_pause() {
            self.pause(id, cx);
        }
    }

    pub fn resume_all(&mut self, cx: &mut Context<Self>) {
        for id in self.known.to_resume() {
            self.resume(id, cx);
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

    pub fn is_exporting(&self) -> bool {
        !self.exports.is_empty()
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
            let mut snapshot = Snapshot::clone(self.snapshot());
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
        is_held: false,
    })
}
