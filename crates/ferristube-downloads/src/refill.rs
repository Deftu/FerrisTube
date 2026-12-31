use std::collections::VecDeque;
use std::future::pending;
use std::sync::Arc;
use std::time::Duration;

use jiff::Timestamp;
use log::Level;
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::{JoinError, JoinHandle};
use tokio::time::{Instant, sleep_until};

use crate::download::{Done, End, Job, Task};
use crate::engine::Queue;
use crate::manifest::Stage;
use crate::problem::{Problem, ProblemKind};
use crate::video_id::VideoId;

pub type Reply = oneshot::Sender<Result<(), Problem>>;

// How slowly finished downloads get what they lack.
#[derive(Clone, Copy, Debug)]
pub struct Pace {
    // After the start.
    pub first: Duration,
    pub between: Duration,
    // While YouTube can't be reached, or gets too many requests.
    pub after_trouble: Duration,
}

impl Default for Pace {
    fn default() -> Self {
        let minutes = |minutes: u64| Duration::from_secs(minutes * 60);
        Self { first: Duration::from_secs(30), between: Duration::from_secs(20), after_trouble: minutes(15) }
    }
}

// Asks YouTube again about finished downloads, one after the other.
pub struct Refills {
    pace: Pace,
    next: Instant,
    // By the person. They don't wait.
    asked: VecDeque<Asked>,
    running: Option<Refill>,
    // Not tried again before the others had their turn.
    unreachable: Vec<VideoId>,
}

struct Asked {
    id: VideoId,
    wants_comments: bool,
    reply: Reply,
}

struct Refill {
    id: VideoId,
    task: JoinHandle<Done>,
    stop: watch::Sender<bool>,
    reply: Option<Reply>,
}

pub enum RefillEvent {
    Due,
    Done(Result<Box<Done>, JoinError>),
}

impl Refills {
    pub fn new(pace: Pace) -> Self {
        let next = Instant::now() + pace.first;
        Self { pace, next, asked: VecDeque::new(), running: None, unreachable: Vec::new() }
    }

    pub fn is_filling(&self, id: VideoId) -> bool {
        self.running.as_ref().is_some_and(|running| running.id == id)
    }

    // `is_wanted` says whether a download lacks something.
    pub async fn event(&mut self, is_wanted: bool) -> RefillEvent {
        match &mut self.running {
            Some(running) => RefillEvent::Done((&mut running.task).await.map(Box::new)),
            None if is_wanted => {
                sleep_until(self.next).await;
                RefillEvent::Due
            }
            None => pending().await,
        }
    }
}

impl Queue {
    pub fn ask_for_refill(&mut self, id: VideoId, wants_comments: bool, reply: Reply) {
        let result = self.known(id).and_then(|entry| match entry.manifest.stage {
            Stage::Finished(_) => Ok(()),
            _ => Err(Problem::new(ProblemKind::NotFinished, "This video isn't downloaded yet.")),
        });
        if let Err(problem) = result {
            // Whoever asked may not care about the answer.
            let _ = reply.send(Err(problem));
            return;
        }
        self.refills.asked.push_back(Asked { id, wants_comments, reply });
        self.refill_next(false);
    }

    // Nobody waits for these, so the downloads come first.
    pub fn lacks_something(&self) -> bool {
        self.running.is_none() && self.problem.is_none() && self.next_lacking().is_some()
    }

    fn next_lacking(&self) -> Option<VideoId> {
        let now = Timestamp::now();
        let lacking = self.entries.iter().map(|entry| &entry.manifest).filter(|manifest| manifest.is_due(now));
        let last = |id| self.refills.unreachable.iter().position(|other| *other == id).map_or(0, |place| place + 1);
        lacking.min_by_key(|manifest| last(manifest.id)).map(|manifest| manifest.id)
    }

    // `is_due` is for the ones that nobody asked for.
    pub fn refill_next(&mut self, is_due: bool) {
        if self.refills.running.is_some() {
            return;
        }
        // One can have been removed since it was asked for.
        self.refills.asked.retain(|asked| self.entries.iter().any(|entry| entry.manifest.id == asked.id));
        let (id, wants_comments, reply) = match self.refills.asked.pop_front() {
            Some(asked) => (asked.id, asked.wants_comments, Some(asked.reply)),
            None => match self.next_lacking().filter(|_| is_due) {
                Some(id) => (id, false, None),
                None => return,
            },
        };
        let Some(entry) = self.entries.iter().find(|entry| entry.manifest.id == id) else { return };
        let mut manifest = entry.manifest.clone();
        manifest.has_details = false;
        manifest.wants_comments |= wants_comments;
        let (stop, stopped) = watch::channel(false);
        // Nothing listens to its news: the result comes at the end.
        let (tell, _) = mpsc::unbounded_channel();
        let job = Job {
            task: Task::Refill,
            manifest,
            folder: self.engine.store.folder(id),
            found: None,
            site: self.engine.site.clone(),
            community: self.engine.community.clone(),
            client: self.engine.client.clone(),
            disk: self.engine.disk.clone(),
            progress: Arc::default(),
            stop: stopped,
            news: tell,
        };
        self.refills.running = Some(Refill { id, task: tokio::spawn(job.run()), stop, reply });
    }

    pub async fn finish_refill(&mut self, done: Result<Box<Done>, JoinError>) {
        let Some(Refill { id, reply, .. }) = self.refills.running.take() else { return };
        let result = match done {
            Ok(done) => self.settle_refill(id, *done).await,
            Err(error) => {
                log::error!("downloads: {error}");
                self.fail_refill(id).await;
                Err(Problem::new(ProblemKind::Other, "Something went wrong in FerrisTube. Try again."))
            }
        };
        let is_trouble = |problem: &Problem| {
            matches!(problem.kind, ProblemKind::Network | ProblemKind::TooManyRequests | ProblemKind::BotCheck)
        };
        let pace = self.refills.pace;
        let wait = if result.as_ref().is_err_and(is_trouble) { pace.after_trouble } else { pace.between };
        self.refills.next = Instant::now() + wait;
        if let Some(reply) = reply {
            let _ = reply.send(result);
        }
        self.refill_next(false);
    }

    async fn settle_refill(&mut self, id: VideoId, done: Done) -> Result<(), Problem> {
        self.refills.unreachable.retain(|other| *other != id);
        match done.result {
            Ok(()) => {
                let Some(entry) = self.entry(id) else { return Ok(()) };
                let mut manifest = done.manifest;
                let is_whole = manifest.missing.is_empty() && !manifest.title.is_empty();
                (manifest.tries, manifest.tried) = match is_whole {
                    true => (0, None),
                    false => (entry.manifest.tries.saturating_add(1), Some(Timestamp::now())),
                };
                entry.manifest = manifest;
                self.refresh(id);
                self.write(id).await
            }
            Err(End::Stopped) => Err(Problem::closed()),
            // That says nothing about the video.
            Err(End::Failed(problem)) if problem.kind == ProblemKind::Network => {
                self.refills.unreachable.push(id);
                Err(problem)
            }
            Err(End::Failed(problem)) => {
                self.fail_refill(id).await;
                Err(problem)
            }
        }
    }

    async fn fail_refill(&mut self, id: VideoId) {
        let Some(entry) = self.entry(id) else { return };
        entry.manifest.tries = entry.manifest.tries.saturating_add(1);
        entry.manifest.tried = Some(Timestamp::now());
        if let Err(problem) = self.write(id).await {
            id.note(Level::Warn, format_args!("{problem}"));
        }
    }

    // Before something else happens to its files.
    pub async fn stop_refill(&mut self, id: Option<VideoId>) {
        let Some(running) = self.refills.running.take_if(|running| id.is_none_or(|id| running.id == id)) else {
            return;
        };
        // It listens to nothing else once it's over.
        let _ = running.stop.send(true);
        if let Err(error) = running.task.await {
            log::error!("downloads: {error}");
        }
        if let Some(reply) = running.reply {
            let _ = reply.send(Err(Problem::new(ProblemKind::Cancelled, "Cancelled.")));
        }
    }
}
