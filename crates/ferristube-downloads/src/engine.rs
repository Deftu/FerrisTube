use std::future::pending;
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;
use std::time::Duration;

use jiff::Timestamp;
use log::Level;
use reqwest::Client;
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::{JoinError, JoinHandle};
use tokio::time::{Instant, sleep_until};

use crate::choice::Choice;
use crate::disk::Disk;
use crate::download::{Done, End, Job, Progress, Task, blocking};
use crate::downloads::Request;
use crate::info::Info;
use crate::item::{Damaged, Item, Snapshot, State};
use crate::manifest::{Manifest, Stage};
use crate::problem::{Problem, ProblemKind};
use crate::refill::{Pace, RefillEvent, Refills, Reply};
use crate::saved::Saved;
use crate::site::{Community, Site, SiteVideo};
use crate::store::{Loaded, Store, write_order};
use crate::video_id::VideoId;

const PUBLISH_INTERVAL: Duration = Duration::from_millis(250);
// How far the shown speed moves towards the newest measurement.
const SPEED_WEIGHT: f64 = 0.2;

pub enum Command {
    Add(Vec<Request>),
    Pause(VideoId),
    Resume(VideoId),
    Cancel(VideoId),
    Remove(VideoId),
    Discard(VideoId),
    Move { id: VideoId, before: Option<VideoId> },
    Hold(bool),
    Close,
}

pub enum Order {
    Command(Command, oneshot::Sender<Result<(), Problem>>),
    Saved(VideoId, oneshot::Sender<Result<Saved, Problem>>),
    Refill { id: VideoId, wants_comments: bool, reply: Reply },
}

pub struct Engine {
    pub store: Store,
    pub site: Arc<dyn Site>,
    pub community: Arc<dyn Community>,
    pub pace: Pace,
    pub is_held: bool,
    pub client: Client,
    pub disk: Disk,
    pub orders: mpsc::UnboundedReceiver<Order>,
    pub snapshots: watch::Sender<Arc<Snapshot>>,
}

pub struct Entry {
    pub manifest: Manifest,
    // Spares YouTube a request when a paused download goes on.
    found: Option<Arc<dyn SiteVideo>>,
    item: Arc<Item>,
}

pub struct Running {
    id: VideoId,
    task: JoinHandle<Done>,
    stop: watch::Sender<bool>,
    news: mpsc::UnboundedReceiver<Box<Manifest>>,
    progress: Arc<Progress>,
    speed: f64,
    measured: (Instant, u64),
}

pub struct Queue {
    pub engine: Engine,
    pub entries: Vec<Entry>,
    damaged: Arc<[Damaged]>,
    pub problem: Option<Problem>,
    pub running: Option<Running>,
    pub refills: Refills,
    has_changed: bool,
    published: Instant,
    is_held: bool,
    is_closed: bool,
}

enum Event {
    Order(Option<Order>),
    News(Box<Manifest>),
    Done(Box<Done>),
    Broken(JoinError),
    Refill(RefillEvent),
    Publish,
}

impl Engine {
    pub async fn run(mut self) {
        let (engine, loaded) = {
            let loading = blocking(move || {
                let loaded = self.store.load();
                Ok((self, loaded))
            });
            let Ok(loaded) = loading.await else { return };
            loaded
        };
        let (loaded, problem) = match loaded {
            Ok(loaded) => (loaded, None),
            Err(problem) => (Loaded::default(), Some(problem)),
        };
        let queue = Queue {
            entries: loaded.manifests.into_iter().map(|manifest| Entry::new(manifest, &engine.store)).collect(),
            refills: Refills::new(engine.pace),
            is_held: engine.is_held,
            engine,
            damaged: loaded.damaged.into(),
            problem,
            running: None,
            has_changed: true,
            published: Instant::now(),
            is_closed: false,
        };
        queue.run().await;
    }
}

impl Entry {
    fn new(manifest: Manifest, store: &Store) -> Self {
        let item = Arc::new(item(&manifest, store, None));
        Self { manifest, found: None, item }
    }
}

fn item(manifest: &Manifest, store: &Store, running: Option<&Running>) -> Item {
    let folder = store.folder(manifest.id);
    // The manifest in memory is as old as the last news.
    let saved = running.map(|running| running.progress.saved.load(Relaxed));
    Item {
        id: manifest.id,
        title: manifest.title.clone(),
        channel: manifest.channel.clone(),
        info: manifest.info.clone(),
        duration: manifest.duration,
        choice: manifest.choice.clone(),
        quality: manifest.video.as_ref().and_then(|video| video.label.clone()),
        added: manifest.added,
        thumbnail: manifest.thumbnail.as_ref().map(|name| folder.path().join(name)),
        saved: saved.unwrap_or_else(|| manifest.saved()),
        size: manifest.size(),
        missing: manifest.missing.clone(),
        state: match (&manifest.stage, running) {
            (_, Some(running)) => State::Downloading { speed: running.speed as u64 },
            (Stage::Waiting, _) => State::Waiting,
            (Stage::Paused(problem), _) => State::Paused(problem.clone()),
            (Stage::Failed(problem), _) => State::Failed(problem.clone()),
            (Stage::Finished(at), _) => State::Finished(*at),
        },
    }
}

impl Running {
    fn measure(&mut self) {
        let (at, before) = self.measured;
        let seconds = at.elapsed().as_secs_f64();
        if seconds >= PUBLISH_INTERVAL.as_secs_f64() / 2.0 {
            let saved = self.progress.saved.load(Relaxed);
            let now = saved.saturating_sub(before) as f64 / seconds;
            self.speed = if self.speed == 0.0 { now } else { self.speed + (now - self.speed) * SPEED_WEIGHT };
            if self.speed < 1.0 {
                self.speed = 0.0;
            }
            self.measured = (Instant::now(), saved);
        }
    }
}

impl Queue {
    async fn run(mut self) {
        self.publish();
        while !self.is_closed {
            self.start_next();
            match self.next_event().await {
                Event::Order(Some(Order::Command(command, reply))) => {
                    let result = self.obey(command).await;
                    // Whoever asked may not care about the answer.
                    let _ = reply.send(result);
                }
                Event::Order(Some(Order::Saved(id, reply))) => {
                    let _ = reply.send(self.saved(id).await);
                }
                Event::Order(Some(Order::Refill { id, wants_comments, reply })) => {
                    self.ask_for_refill(id, wants_comments, reply);
                }
                Event::Order(None) => break,
                Event::News(manifest) => {
                    let id = manifest.id;
                    if let Some(entry) = self.entry(id) {
                        entry.manifest = *manifest;
                    }
                    self.refresh(id);
                }
                Event::Done(done) => {
                    let id = done.manifest.id;
                    self.running = None;
                    self.settle(*done, Stage::Waiting).await;
                    self.refresh(id);
                }
                Event::Broken(error) => self.fail_broken(&error).await,
                Event::Refill(RefillEvent::Due) => self.refill_next(true),
                Event::Refill(RefillEvent::Done(done)) => self.finish_refill(done).await,
                Event::Publish => self.publish(),
            }
        }
        self.stop_refill(None).await;
        self.halt(Stage::Waiting).await;
        self.publish();
    }

    async fn next_event(&mut self) -> Event {
        let is_running = self.running.is_some();
        let publish_at = self.published + PUBLISH_INTERVAL;
        let lacks_something = !self.is_held && self.lacks_something();
        let progress = async {
            match &mut self.running {
                Some(running) => tokio::select! {
                    biased;
                    Some(news) = running.news.recv() => Event::News(news),
                    done = &mut running.task => match done {
                        Ok(done) => Event::Done(Box::new(done)),
                        Err(error) => Event::Broken(error),
                    },
                },
                None => pending().await,
            }
        };
        tokio::select! {
            order = self.engine.orders.recv() => Event::Order(order),
            event = progress => event,
            event = self.refills.event(lacks_something) => Event::Refill(event),
            () = sleep_until(publish_at), if self.has_changed || is_running => Event::Publish,
        }
    }

    pub fn entry(&mut self, id: VideoId) -> Option<&mut Entry> {
        self.entries.iter_mut().find(|entry| entry.manifest.id == id)
    }

    pub fn known(&mut self, id: VideoId) -> Result<&mut Entry, Problem> {
        self.entry(id).ok_or_else(Problem::not_found)
    }

    pub fn refresh(&mut self, id: VideoId) {
        let running = self.running.as_ref().filter(|running| running.id == id);
        if let Some(entry) = self.entries.iter_mut().find(|entry| entry.manifest.id == id) {
            let item = item(&entry.manifest, &self.engine.store, running);
            if *entry.item != item {
                entry.item = Arc::new(item);
                self.has_changed = true;
            }
        }
    }

    fn publish(&mut self) {
        self.published = Instant::now();
        if let Some(running) = &mut self.running {
            running.measure();
            let id = running.id;
            self.refresh(id);
        }
        if self.has_changed {
            self.has_changed = false;
            self.engine.snapshots.send_replace(Arc::new(Snapshot {
                is_loaded: true,
                items: self.entries.iter().map(|entry| entry.item.clone()).collect(),
                damaged: self.damaged.clone(),
                problem: self.problem.clone(),
            }));
        }
    }

    fn start_next(&mut self) {
        if self.running.is_some() || self.problem.is_some() || self.is_held {
            return;
        }
        let refills = &self.refills;
        let is_next =
            |entry: &&mut Entry| entry.manifest.stage == Stage::Waiting && !refills.is_filling(entry.manifest.id);
        let Some(entry) = self.entries.iter_mut().find(is_next) else { return };
        let id = entry.manifest.id;
        id.note(Level::Info, format_args!("it begins"));
        let progress = Arc::<Progress>::default();
        let saved = entry.manifest.saved();
        progress.saved.store(saved, Relaxed);
        let (stop, stopped) = watch::channel(false);
        let (tell, news) = mpsc::unbounded_channel();
        let job = Job {
            task: Task::Download,
            manifest: entry.manifest.clone(),
            folder: self.engine.store.folder(id),
            found: entry.found.take(),
            site: self.engine.site.clone(),
            community: self.engine.community.clone(),
            client: self.engine.client.clone(),
            disk: self.engine.disk.clone(),
            progress: progress.clone(),
            stop: stopped,
            news: tell,
        };
        let task = tokio::spawn(job.run());
        self.running = Some(Running { id, task, stop, news, progress, speed: 0.0, measured: (Instant::now(), saved) });
        self.refresh(id);
    }

    // `stopped` is what a download that didn't end by itself becomes.
    async fn settle(&mut self, done: Done, stopped: Stage) {
        let Done { mut manifest, found, result } = done;
        match &result {
            Ok(()) => manifest.id.note(Level::Info, format_args!("it's finished")),
            Err(End::Stopped) => manifest.id.note(Level::Info, format_args!("it stopped")),
            Err(End::Failed(problem)) => manifest.id.note(Level::Warn, format_args!("it failed: {problem}")),
        }
        manifest.stage = match result {
            Ok(()) => Stage::Finished(Timestamp::now()),
            Err(End::Stopped) => stopped,
            Err(End::Failed(problem)) if problem.kind == ProblemKind::DiskFull => Stage::Paused(Some(problem)),
            Err(End::Failed(problem)) => Stage::Failed(problem),
        };
        let is_finished = matches!(manifest.stage, Stage::Finished(_));
        let id = manifest.id;
        if let Some(entry) = self.entry(id) {
            entry.manifest = manifest;
            entry.found = found.filter(|_| !is_finished);
        }
        if let Err(problem) = self.write(id).await {
            id.note(Level::Warn, format_args!("{problem}"));
        }
    }

    async fn halt(&mut self, stopped: Stage) {
        let Some(running) = self.running.take() else { return };
        // It listens to nothing else once it's over.
        let _ = running.stop.send(true);
        match running.task.await {
            Ok(done) => self.settle(done, stopped).await,
            Err(error) => log::error!("downloads: {error}"),
        }
        self.refresh(running.id);
    }

    async fn fail_broken(&mut self, error: &JoinError) {
        log::error!("downloads: {error}");
        let Some(running) = self.running.take() else { return };
        let problem = Problem::new(ProblemKind::Other, "Something went wrong in FerrisTube. Try again.");
        if let Err(problem) = self.set_stage(running.id, Stage::Failed(problem)).await {
            running.id.note(Level::Warn, format_args!("{problem}"));
        }
    }

    pub async fn write(&mut self, id: VideoId) -> Result<(), Problem> {
        let folder = self.engine.store.folder(id);
        let manifest = self.known(id)?.manifest.clone();
        blocking(move || folder.write_manifest(&manifest)).await
    }

    async fn write_order(&mut self) -> Result<(), Problem> {
        let order: Vec<_> = self.entries.iter().map(|entry| entry.manifest.id).collect();
        let root = self.engine.store.root().to_owned();
        blocking(move || write_order(&root, &order)).await
    }

    fn is_running(&self, id: VideoId) -> bool {
        self.running.as_ref().is_some_and(|running| running.id == id)
    }

    async fn obey(&mut self, command: Command) -> Result<(), Problem> {
        match command {
            Command::Close => self.is_closed = true,
            Command::Hold(is_held) => {
                self.is_held = is_held;
                if is_held {
                    self.stop_refill(None).await;
                    self.halt(Stage::Waiting).await;
                }
            }
            _ if self.problem.is_some() => return self.problem.clone().map_or(Ok(()), Err),
            Command::Add(requests) => self.add_all(requests).await?,
            Command::Pause(id) => self.pause(id).await?,
            Command::Resume(id) => {
                let manifest = &mut self.known(id)?.manifest;
                manifest.has_agreed |=
                    matches!(&manifest.stage, Stage::Failed(problem) if problem.kind == ProblemKind::Warning);
                self.set_stage(id, Stage::Waiting).await?;
            }
            Command::Cancel(id) => {
                if matches!(self.known(id)?.manifest.stage, Stage::Finished(_)) {
                    return Err(already_downloaded());
                }
                self.remove(id).await?;
            }
            Command::Remove(id) => self.remove(id).await?,
            Command::Discard(id) => self.discard(id).await?,
            Command::Move { id, before } => self.move_before(id, before).await?,
        }
        Ok(())
    }

    // The ones that can be added are, whatever is wrong with the others.
    async fn add_all(&mut self, requests: Vec<Request>) -> Result<(), Problem> {
        let mut result = Ok(());
        for request in requests {
            let added = self.add(request).await;
            result = result.and(added);
        }
        result.and(self.write_order().await)
    }

    async fn add(&mut self, request: Request) -> Result<(), Problem> {
        let id = request.id;
        if let Some(entry) = self.entry(id) {
            if matches!(entry.manifest.stage, Stage::Finished(_)) {
                return Err(already_downloaded());
            }
            entry.manifest.wants_comments = request.wants_comments;
            entry.manifest.has_agreed |= request.has_agreed;
            if entry.manifest.choice != request.choice {
                self.choose_again(id, request.choice).await?;
            }
            return self.set_stage(id, Stage::Waiting).await;
        }
        let damaged = self.damaged.iter().find(|damaged| damaged.id == id);
        if let Some(newer) = damaged.filter(|damaged| damaged.problem.kind == ProblemKind::NewerVersion) {
            return Err(newer.problem.clone());
        }
        // The folder is only made, and locked, when there is something to put in it.
        self.engine.store.lock()?;
        let mut manifest = Manifest::new(id, request.choice, request.title, request.channel);
        manifest.wants_comments = request.wants_comments;
        manifest.has_agreed = request.has_agreed;
        manifest.info = Info { playlist: request.playlist, ..Info::default() }.into();
        let (folder, written) = (self.engine.store.folder(id), manifest.clone());
        blocking(move || {
            folder.create()?;
            folder.write_manifest(&written)
        })
        .await?;
        self.damaged = self.damaged.iter().filter(|damaged| damaged.id != id).cloned().collect();
        self.entries.push(Entry::new(manifest, &self.engine.store));
        self.has_changed = true;
        Ok(())
    }

    // What was saved of the old choice goes.
    async fn choose_again(&mut self, id: VideoId, choice: Choice) -> Result<(), Problem> {
        if self.is_running(id) {
            self.halt(Stage::Waiting).await;
        }
        let folder = self.engine.store.folder(id);
        let old = self.known(id)?.manifest.clone();
        if matches!(old.stage, Stage::Finished(_)) {
            return Err(already_downloaded());
        }
        let mut new = Manifest::new(id, choice, old.title.clone(), old.channel.clone());
        (new.added, new.wants_comments, new.has_agreed) = (old.added, old.wants_comments, old.has_agreed);
        new.info = Info { playlist: old.info.playlist.clone(), ..Info::default() }.into();
        let written = new.clone();
        blocking(move || {
            folder.remove(&old)?;
            folder.create()?;
            folder.write_manifest(&written)
        })
        .await?;
        self.known(id)?.manifest = new;
        self.refresh(id);
        Ok(())
    }

    async fn pause(&mut self, id: VideoId) -> Result<(), Problem> {
        if self.is_running(id) {
            self.halt(Stage::Paused(None)).await;
            return Ok(());
        }
        self.set_stage(id, Stage::Paused(None)).await
    }

    async fn set_stage(&mut self, id: VideoId, stage: Stage) -> Result<(), Problem> {
        let is_running = self.is_running(id);
        let entry = self.known(id)?;
        if is_running || matches!(entry.manifest.stage, Stage::Finished(_)) || entry.manifest.stage == stage {
            return Ok(());
        }
        entry.manifest.stage = stage;
        self.refresh(id);
        self.write(id).await
    }

    async fn remove(&mut self, id: VideoId) -> Result<(), Problem> {
        if let Some(damaged) = self.damaged.iter().find(|damaged| damaged.id == id) {
            let message = format!("This download is damaged. Delete its folder yourself: {}", damaged.folder.display());
            return Err(Problem::new(ProblemKind::Damaged, message));
        }
        if self.is_running(id) {
            self.halt(Stage::Paused(None)).await;
        }
        self.stop_refill(Some(id)).await;
        let folder = self.engine.store.folder(id);
        let manifest = self.known(id)?.manifest.clone();
        if let Err(problem) = blocking(move || folder.remove(&manifest)).await {
            self.look_again(id).await;
            return Err(problem);
        }
        self.entries.retain(|entry| entry.manifest.id != id);
        self.has_changed = true;
        self.write_order().await
    }

    async fn discard(&mut self, id: VideoId) -> Result<(), Problem> {
        if !self.damaged.iter().any(|damaged| damaged.id == id) {
            return Err(Problem::not_found());
        }
        let folder = self.engine.store.folder(id);
        blocking(move || folder.discard()).await?;
        self.damaged = self.damaged.iter().filter(|damaged| damaged.id != id).cloned().collect();
        self.has_changed = true;
        Ok(())
    }

    // Some of the files may be gone after a removal that failed.
    async fn look_again(&mut self, id: VideoId) {
        let folder = self.engine.store.folder(id);
        let Some(entry) = self.entry(id) else { return };
        let names: Vec<_> = entry.manifest.files().map(str::to_owned).collect();
        let check = move || Ok(names.iter().all(|name| folder.path().join(name).exists()));
        if blocking(check).await == Ok(false) {
            let _ = self.fail_missing(id).await;
        }
    }

    async fn fail_missing(&mut self, id: VideoId) -> Problem {
        self.stop_refill(Some(id)).await;
        let problem = Problem::new(ProblemKind::FilesMissing, "Some of this video's files are gone. Try again.");
        if let Some(entry) = self.entry(id) {
            entry.manifest.stage = Stage::Failed(problem.clone());
            entry.manifest.thumbnail = None;
            entry.manifest.captions.clear();
            entry.manifest.has_details = false;
            entry.manifest.info.edit().forget_files();
        }
        self.refresh(id);
        if let Err(problem) = self.write(id).await {
            id.note(Level::Warn, format_args!("{problem}"));
        }
        problem
    }

    async fn move_before(&mut self, id: VideoId, before: Option<VideoId>) -> Result<(), Problem> {
        let place = |entries: &[Entry], id| entries.iter().position(|entry| entry.manifest.id == id);
        let from = place(&self.entries, id).ok_or_else(Problem::not_found)?;
        if before == Some(id) {
            return Ok(());
        }
        let entry = self.entries.remove(from);
        let to = before.and_then(|before| place(&self.entries, before)).unwrap_or(self.entries.len());
        self.entries.insert(to, entry);
        self.has_changed = true;
        self.write_order().await
    }

    async fn saved(&mut self, id: VideoId) -> Result<Saved, Problem> {
        let folder = self.engine.store.folder(id);
        let manifest = self.known(id)?.manifest.clone();
        let is_finished = matches!(manifest.stage, Stage::Finished(_));
        let found = blocking(move || {
            let saved = Saved::read(&manifest, folder)?;
            let is_whole = manifest.video.iter().chain(&manifest.audio).all(|media| {
                let path = saved.folder.path().join(&media.name);
                path.metadata().is_ok_and(|metadata| Some(metadata.len()) == media.size)
            });
            Ok(is_whole.then_some(saved))
        });
        match found.await {
            Ok(Some(saved)) => Ok(saved),
            Ok(None) if is_finished => Err(self.fail_missing(id).await),
            Ok(None) => Err(Problem::not_found()),
            Err(problem) => Err(problem),
        }
    }
}

fn already_downloaded() -> Problem {
    Problem::new(ProblemKind::AlreadyDownloaded, "This video is already downloaded.")
}
