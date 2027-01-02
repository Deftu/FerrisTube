mod ask;
mod export;
mod notice;
mod options;
mod page;
mod row;

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use ferristube_backend::Backend;
use ferristube_backend::downloads::{KnownDownloads, Round, Viewers};
use ferristube_downloads::{Disk, Downloads, Item, Pace, Problem, ProblemKind, Setup, Snapshot, State, VideoId};
use ferristube_phone_sys::{DownloadPress, Network, download_presses};
use ferristube_text::{self as text, Text};
use futures::StreamExt;
use gpui::prelude::*;
use gpui::{App, Context, Entity, EventEmitter, Global, SharedString, Subscription, Task};

use self::ask::Asking;
pub use self::ask::{can_download, download_entry};
use self::export::Export;
use self::notice::Away;
pub use self::page::DownloadsPage;
use crate::Phone;
use crate::account::Deed;
use crate::connection::Connection;
use crate::settings::Settings;
use crate::sheet::Menu;
use crate::tools::Tools;
use crate::video::Video;

const FOLDER: &str = "downloads";

struct Shared(Entity<DownloadList>);

impl Global for Shared {}

pub enum DownloadEvent {
    Say(SharedString),
    Menu(Menu),
    // In place of the one with the same number, if that one is still open.
    Renew(Menu),
    Needs(Deed),
    Play(Rc<Video>),
    // To the list.
    Open,
}

// The app's one list of downloads.
pub struct DownloadList {
    backend: Backend,
    downloads: Downloads,
    disk: Disk,
    known: KnownDownloads,
    round: Round,
    exports: HashMap<VideoId, Export>,
    asking: Option<Asking>,
    menus: u64,
    // Nothing until the phone has said.
    network: Option<Network>,
    // Nothing downloads until there's a connection that it may use.
    is_held: bool,
    // The system has ended what keeps the app running, until the person comes back.
    is_stopped: bool,
    away: Away,
    _follow: Task<()>,
    _networks: Subscription,
    _presses: Task<()>,
}

impl EventEmitter<DownloadEvent> for DownloadList {}

impl DownloadList {
    pub fn start(cx: &mut App) {
        let backend = cx.global::<Backend>().clone();
        let disk = Disk::default();
        let viewers = Viewers::new(cx.global::<Tools>().running().clone());
        let downloads = Downloads::open(Setup {
            root: cx.global::<Phone>().folders.files.join(FOLDER),
            runtime: backend.runtime.clone(),
            client: backend.youtube.client().clone(),
            site: Arc::new(backend.youtube.clone()),
            community: viewers.clone(),
            disk: disk.clone(),
            pace: Pace::default(),
            is_held: true,
        });
        let list = cx.new(|cx| Self {
            _follow: Self::follow(&downloads, cx),
            _networks: cx.observe_global::<Connection>(Self::follow_network),
            _presses: Self::follow_presses(cx),
            backend,
            downloads,
            disk,
            known: KnownDownloads::default(),
            round: Round::default(),
            exports: HashMap::new(),
            asking: None,
            menus: 0,
            network: None,
            is_held: true,
            is_stopped: false,
            away: Away::default(),
        });
        cx.observe_global::<Tools>(move |cx| viewers.set(cx.global::<Tools>().running().clone())).detach();
        list.update(cx, |list, cx| {
            list.follow_network(cx);
            list.tidy_exports(cx);
        });
        cx.on_app_quit({
            let list = list.clone();
            move |cx| {
                list.update(cx, |list, _| list.close());
                async {}
            }
        })
        .detach();
        cx.set_global(Shared(list));
    }

    pub fn of(cx: &App) -> Entity<Self> {
        cx.global::<Shared>().0.clone()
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

    fn follow_network(&mut self, cx: &mut Context<Self>) {
        let Some(network) = Connection::network(cx).filter(|network| self.network != Some(*network)) else { return };
        let is_back = self.network.replace(network) == Some(Network::None);
        self.follow_hold(cx);
        if is_back {
            self.retry_lost(cx);
        }
    }

    fn follow_presses(cx: &Context<Self>) -> Task<()> {
        let mut presses = download_presses();
        cx.spawn(async move |this, cx| {
            while let Some(press) = presses.next().await {
                let pressed = this.update(cx, |this, cx| match press {
                    DownloadPress::Open => cx.emit(DownloadEvent::Open),
                    DownloadPress::Pause => this.pause_all(cx),
                    DownloadPress::Stopped => {
                        // As long as the person sees the app, it runs without any help.
                        this.is_stopped = this.is_away();
                        this.follow_hold(cx);
                    }
                });
                if pressed.is_err() {
                    break;
                }
            }
        })
    }

    fn show(&mut self, snapshot: Arc<Snapshot>, cx: &mut Context<Self>) {
        let was_loaded = self.known.snapshot().is_loaded;
        self.away.compare(self.known.snapshot(), &snapshot);
        self.round.follow(&snapshot);
        self.known.show(snapshot);
        if !was_loaded {
            self.retry_lost(cx);
        }
        self.tell_phone(cx);
        cx.notify();
    }

    // The app waits for this before it ends.
    fn close(&self) {
        self.exports.values().for_each(Export::cancel);
        let closed = self.downloads.close();
        self.backend.finish(async move { Ok(closed.await?) });
    }

    // To call whenever what decides it may have changed.
    pub fn follow_hold(&mut self, cx: &mut Context<Self>) {
        let may_cost = !cx.global::<Settings>().downloads_wifi_only;
        let is_held = self.is_stopped
            || match self.network {
                None | Some(Network::None) => true,
                Some(Network::CostsMoney) => !may_cost,
                Some(Network::Free) => false,
            };
        if is_held != self.is_held {
            self.is_held = is_held;
            self.watch(self.downloads.hold(is_held), cx);
            if !is_held {
                self.retry_lost(cx);
            }
        }
        self.tell_phone(cx);
        cx.notify();
    }

    // What only the connection has stopped goes on by itself.
    fn retry_lost(&mut self, cx: &mut Context<Self>) {
        if self.is_held {
            return;
        }
        let is_lost =
            |item: &&Arc<Item>| matches!(&item.state, State::Failed(problem) if problem.kind == ProblemKind::Network);
        let lost: Vec<_> = self.known.snapshot().items.iter().filter(is_lost).map(|item| item.id).collect();
        for id in lost {
            self.resume(id, cx);
        }
    }

    // Why nothing goes on although something waits.
    pub fn waits_for(&self) -> Option<Text> {
        match self.network {
            _ if !self.is_held => None,
            Some(Network::CostsMoney) => Some(text::phone_downloads::WAITS_FOR_WIFI),
            _ => Some(text::phone_downloads::WAITS_FOR_CONNECTION),
        }
    }

    pub fn is_offline(&self) -> bool {
        self.network == Some(Network::None)
    }

    pub fn known(&self) -> &KnownDownloads {
        &self.known
    }

    pub fn downloads(&self) -> &Downloads {
        &self.downloads
    }

    // How many wait or download.
    pub fn active(&self) -> usize {
        self.round.active
    }

    // Whether something goes on that shouldn't be cut off. What only waits for Wi-Fi can take days.
    pub fn is_busy(&self) -> bool {
        !self.exports.is_empty() || (self.active() > 0 && self.waits_for().is_none())
    }

    // What downloads may still fill. Nothing if the phone doesn't say.
    pub fn free_space(&self, cx: &App) -> Task<Option<u64>> {
        let (disk, folder) = (self.disk.clone(), cx.global::<Phone>().folders.files.clone());
        cx.background_spawn(async move { Some((disk.free)(&folder).ok()?.saturating_sub(disk.kept_free)) })
    }

    pub fn pause(&mut self, id: VideoId, cx: &mut Context<Self>) {
        self.watch(self.downloads.pause(id), cx);
    }

    pub fn resume(&mut self, id: VideoId, cx: &mut Context<Self>) {
        self.watch(self.downloads.resume(id), cx);
    }

    fn pause_all(&mut self, cx: &mut Context<Self>) {
        for id in self.known.to_pause() {
            self.pause(id, cx);
        }
    }

    fn cancel(&mut self, id: VideoId, cx: &mut Context<Self>) {
        self.watch(self.downloads.cancel(id), cx);
    }

    fn remove(&mut self, id: VideoId, cx: &mut Context<Self>) {
        let Some(export) = self.exports.remove(&id) else { return self.watch(self.downloads.remove(id), cx) };
        cx.spawn(async move |this, cx| {
            // Until then it reads the download's files.
            export.ended().await;
            let _ = this.update(cx, |this, cx| this.watch(this.downloads.remove(id), cx));
        })
        .detach();
    }

    // For one whose files say nothing any more.
    fn discard(&mut self, id: VideoId, cx: &mut Context<Self>) {
        self.watch(self.downloads.discard(id), cx);
    }

    fn watch(&self, work: impl Future<Output = Result<(), Problem>> + 'static, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            if let Err(problem) = work.await {
                let _ = this.update(cx, |_, cx| Self::tell(&problem, cx));
            }
        })
        .detach();
    }

    fn tell(problem: &Problem, cx: &mut Context<Self>) {
        if !matches!(problem.kind, ProblemKind::Closed | ProblemKind::Cancelled) {
            cx.emit(DownloadEvent::Say(problem.text().into()));
        }
    }
}
