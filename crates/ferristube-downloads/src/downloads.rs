use std::path::PathBuf;
use std::sync::Arc;

use anyhow::Result as AnyResult;
use ferristube_innertube::Cue;
use futures::FutureExt;
use futures::future::BoxFuture;
use reqwest::Client;
use tokio::runtime::Handle;
use tokio::sync::{mpsc, oneshot, watch};

use crate::captions::SavedCue;
use crate::choice::{Choice, Offer};
use crate::comments::{MOST as MOST_COMMENTS, SavedComment};
use crate::disk::Disk;
use crate::download::blocking;
use crate::engine::{Command, Engine, Order};
use crate::export::{ExportProgress, ExportTarget, Exported, export};
use crate::info::PlaylistInfo;
use crate::item::Snapshot;
use crate::problem::{Problem, ProblemKind};
use crate::refill::Pace;
use crate::saved::Saved;
use crate::site::{Community, Site, SiteStream, Track};
use crate::store::Store;
use crate::video_id::VideoId;
use crate::why::Why;

pub struct Setup {
    // Made when the first video is added.
    pub root: PathBuf,
    pub runtime: Handle,
    pub client: Client,
    // An `Arc<YouTube>`, in an `Arc` of its own.
    pub site: Arc<dyn Site>,
    pub community: Arc<dyn Community>,
    pub disk: Disk,
    pub pace: Pace,
    // Whether `hold` is on from the start.
    pub is_held: bool,
}

#[derive(Clone, Debug)]
pub struct Request {
    pub id: VideoId,
    pub choice: Choice,
    // Shown until YouTube has answered. May be empty.
    pub title: String,
    pub channel: String,
    // The one it was chosen from.
    pub playlist: Option<PlaylistInfo>,
    pub wants_comments: bool,
    // To what YouTube warns of before this video.
    pub has_agreed: bool,
}

// Nothing here blocks. Every call takes effect even if its answer is dropped.
#[derive(Clone)]
pub struct Downloads {
    orders: mpsc::UnboundedSender<Order>,
    snapshots: watch::Receiver<Arc<Snapshot>>,
    site: Arc<dyn Site>,
    runtime: Handle,
    disk: Disk,
    root: PathBuf,
}

impl Downloads {
    // Goes on with what was waiting or downloading when the app closed.
    pub fn open(setup: Setup) -> Self {
        let Setup { root, runtime, client, site, community, disk, pace, is_held } = setup;
        let (orders, received) = mpsc::unbounded_channel();
        let (sender, snapshots) = watch::channel(Arc::default());
        let engine = Engine {
            store: Store::new(root.clone()),
            site: site.clone(),
            community,
            pace,
            is_held,
            client,
            disk: disk.clone(),
            orders: received,
            snapshots: sender,
        };
        runtime.spawn(engine.run());
        Self { orders, snapshots, site, runtime, disk, root }
    }

    pub fn snapshot(&self) -> Arc<Snapshot> {
        self.snapshots.borrow().clone()
    }

    // Tells about new snapshots, at most four times a second and only when something changed.
    pub fn changes(&self) -> watch::Receiver<Arc<Snapshot>> {
        self.snapshots.clone()
    }

    // What there is to choose from. Asks YouTube. Comes at once without sizes, then again with each size it finds.
    // Dropping it stops the search.
    pub fn offer(&self, id: VideoId) -> mpsc::UnboundedReceiver<Result<Offer, Problem>> {
        let (tell, offers) = mpsc::unbounded_channel();
        let site = self.site.clone();
        self.runtime.spawn(async move {
            tokio::select! {
                () = tell.closed() => {}
                result = look(&*site, id, &tell) => {
                    if let Err(problem) = result {
                        let _ = tell.send(Err(problem));
                    }
                }
            }
        });
        offers
    }

    // Also tries a failed one again. Another choice replaces what isn't finished.
    pub fn add(&self, request: Request) -> impl Future<Output = Result<(), Problem>> + Send + use<> {
        self.add_all(vec![request])
    }

    // Answers with the first problem, if there is one. The others are added.
    pub fn add_all(&self, requests: Vec<Request>) -> impl Future<Output = Result<(), Problem>> + Send + use<> {
        self.command(Command::Add(requests))
    }

    pub fn pause(&self, id: VideoId) -> impl Future<Output = Result<(), Problem>> + Send + use<> {
        self.command(Command::Pause(id))
    }

    // Also tries a failed one again. If a warning stopped it, that's the person's yes to it.
    pub fn resume(&self, id: VideoId) -> impl Future<Output = Result<(), Problem>> + Send + use<> {
        self.command(Command::Resume(id))
    }

    // Deletes what was saved so far. Leaves finished downloads alone.
    pub fn cancel(&self, id: VideoId) -> impl Future<Output = Result<(), Problem>> + Send + use<> {
        self.command(Command::Cancel(id))
    }

    pub fn remove(&self, id: VideoId) -> impl Future<Output = Result<(), Problem>> + Send + use<> {
        self.command(Command::Remove(id))
    }

    // Deletes the folder of a damaged one with all that is in it. Only for a root that nobody else puts files into.
    pub fn discard(&self, id: VideoId) -> impl Future<Output = Result<(), Problem>> + Send + use<> {
        self.command(Command::Discard(id))
    }

    // To the end without `before`. What is downloading goes on.
    pub fn move_before(
        &self,
        id: VideoId,
        before: Option<VideoId>,
    ) -> impl Future<Output = Result<(), Problem>> + Send + use<> {
        self.command(Command::Move { id, before })
    }

    // While it's on, everything waits, and what was downloading goes on afterwards from where it was. For a connection that
    // is gone or costs money.
    pub fn hold(&self, is_held: bool) -> impl Future<Output = Result<(), Problem>> + Send + use<> {
        self.command(Command::Hold(is_held))
    }

    // Stops cleanly, for when the app closes or the folder changes. Wait for the answer.
    pub fn close(&self) -> impl Future<Output = Result<(), Problem>> + Send + use<> {
        let done = self.command(Command::Close);
        let orders = self.orders.clone();
        async move {
            done.await?;
            orders.closed().await;
            Ok(())
        }
    }

    pub fn saved(&self, id: VideoId) -> impl Future<Output = Result<Saved, Problem>> + Send + use<> {
        let (reply, answer) = oneshot::channel();
        // The answer says that it's closed.
        let _ = self.orders.send(Order::Saved(id, reply));
        async move { answer.await.unwrap_or_else(|_| Err(Problem::closed())) }
    }

    // Asks YouTube about a finished download again. What YouTube no longer tells stays.
    pub fn update_details(
        &self,
        id: VideoId,
        wants_comments: bool,
    ) -> impl Future<Output = Result<(), Problem>> + Send + use<> {
        let (reply, answer) = oneshot::channel();
        // The answer says that it's closed.
        let _ = self.orders.send(Order::Refill { id, wants_comments, reply });
        async move { answer.await.unwrap_or_else(|_| Err(Problem::closed())) }
    }

    // Where its files are, or would be.
    pub fn folder(&self, id: VideoId) -> PathBuf {
        self.root.join(id.folder_name())
    }

    // `caption` is a `CaptionInfo::id`. Sorted by start.
    pub fn captions(
        &self,
        saved: &Saved,
        caption: &str,
    ) -> impl Future<Output = Result<Vec<Cue>, Problem>> + Send + use<> {
        let file = saved.caption_files.iter().find(|file| file.info.id == caption).map(|file| file.file.clone());
        let folder = saved.folder.clone();
        let read = blocking(move || {
            let file = file.ok_or_else(|| Problem::because(ProblemKind::NotFound, Why::NoCaptions))?;
            let cues: Vec<SavedCue> = folder.read_json(&file)?;
            Ok(cues.into_iter().map(Cue::from).collect())
        });
        self.spawn(read.boxed())
    }

    // Empty if they weren't wanted.
    pub fn comments(&self, saved: &Saved) -> impl Future<Output = Result<Vec<SavedComment>, Problem>> + Send + use<> {
        let (folder, file) = (saved.folder.clone(), saved.info.comments.clone());
        let read = blocking(move || {
            let Some(file) = file else { return Ok(Vec::new()) };
            let mut comments: Vec<SavedComment> = folder.read_json(&file)?;
            comments.truncate(MOST_COMMENTS);
            Ok(comments)
        });
        self.spawn(read.boxed())
    }

    pub fn export(
        &self,
        id: VideoId,
        target: ExportTarget,
    ) -> (ExportProgress, impl Future<Output = Result<Exported, Problem>> + Send + use<>) {
        let progress = ExportProgress::default();
        let work = self.export_as(id, target, &progress);
        (progress, work)
    }

    // With a progress that somebody may have cancelled already.
    pub fn export_as(
        &self,
        id: VideoId,
        target: ExportTarget,
        progress: &ExportProgress,
    ) -> impl Future<Output = Result<Exported, Problem>> + Send + use<> {
        let (shown, saved, disk, root) = (progress.clone(), self.saved(id), self.disk.clone(), self.root.clone());
        let work = async move {
            let saved = saved.await?;
            blocking(move || export(&saved, &target, &root, &disk, &shown)).await
        };
        self.spawn(work.boxed())
    }

    fn command(&self, command: Command) -> impl Future<Output = Result<(), Problem>> + Send + use<> {
        let (reply, answer) = oneshot::channel();
        // The answer says that it's closed.
        let _ = self.orders.send(Order::Command(command, reply));
        async move { answer.await.unwrap_or_else(|_| Err(Problem::closed())) }
    }

    fn spawn<T: Send + 'static>(
        &self,
        work: BoxFuture<'static, Result<T, Problem>>,
    ) -> impl Future<Output = Result<T, Problem>> + Send + use<T> {
        let task = self.runtime.spawn(work);
        async move {
            task.await.unwrap_or_else(|error| {
                log::error!("downloads: {error}");
                Err(Problem::closed())
            })
        }
    }
}

async fn look(
    site: &dyn Site,
    id: VideoId,
    tell: &mpsc::UnboundedSender<Result<Offer, Problem>>,
) -> Result<(), Problem> {
    let video = site.video(id, false).await.map_err(|error| Problem::from_site(&error))?;
    let mut offer = video.offer().clone();
    let _ = tell.send(Ok(offer.clone()));
    for index in 0..offer.audios.len() {
        let track = Track::Audio(offer.audios[index].track.clone());
        offer.audios[index].size = size(video.stream(&track).await)?;
    }
    for index in 0..offer.videos.len() {
        let track = Track::Video(offer.videos[index].label.clone());
        offer.videos[index].size = size(video.stream(&track).await)?;
        let _ = tell.send(Ok(offer.clone()));
    }
    let _ = tell.send(Ok(offer));
    Ok(())
}

fn size(stream: AnyResult<SiteStream>) -> Result<Option<u64>, Problem> {
    stream.map(|stream| stream.size).map_err(|error| Problem::from_site(&error))
}
