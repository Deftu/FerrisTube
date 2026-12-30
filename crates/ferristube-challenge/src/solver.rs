// Adapted from Aeri (GPL-3.0-only). See THIRD-PARTY.md.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use parking_lot::Mutex;
use reqwest::Client;
use tokio::sync::{Mutex as AsyncMutex, oneshot};
use tokio::task::spawn_blocking;

use crate::script::{Engine, STACK, extract_solver, player_id, signature_timestamp};

const ORIGIN: &str = "https://www.youtube.com";
// The script the TV clients' challenges are made for.
const SCRIPT: &str = "player_ias_tcl.vflset/en_US/base.js";
// Prepared scripts are only good for the solver version that made them.
const SOLVER_VERSION: &str = "0.9.0";
// YouTube releases a new player every few days, and alternates between two during a rollout.
const KEPT_PLAYERS: usize = 2;
const RECHECK: Duration = Duration::from_secs(3600);
// A loaded script takes far more memory than time to load again.
const KEPT_LOADED: Duration = Duration::from_secs(60);
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Clone, Debug, Default)]
pub struct Player {
    pub signature_timestamp: u32,
    id: String,
}

#[derive(Clone, Debug)]
pub enum Challenge {
    // Without it, downloads are throttled.
    N(String),
    Signature(String),
}

struct Job {
    solver: PathBuf,
    challenges: Vec<Challenge>,
    // Nothing if the prepared script doesn't load.
    reply: oneshot::Sender<Option<Result<Vec<String>>>>,
}

pub struct Solver {
    directory: Arc<Path>,
    // Held while a script is prepared.
    current: AsyncMutex<Option<(Player, Instant)>>,
    worker: Mutex<Option<Sender<Job>>>,
}

impl Solver {
    pub fn new(cache: &Path) -> Self {
        let directory = cache.join(format!("solver-{SOLVER_VERSION}"));
        Self { directory: directory.into(), current: AsyncMutex::default(), worker: Mutex::default() }
    }

    pub async fn player(&self, client: &Client) -> Result<Player> {
        let mut current = self.current.lock().await;
        if let Some((player, at)) = &*current
            && at.elapsed() < RECHECK
        {
            // A video is about to open, so the script can load while YouTube answers.
            let (reply, _) = oneshot::channel();
            self.send(Job { solver: self.path(player), challenges: Vec::new(), reply })?;
            return Ok(player.clone());
        }
        let player = self.latest(client).await.context("preparing YouTube's player script")?;
        *current = Some((player.clone(), Instant::now()));
        Ok(player)
    }

    async fn latest(&self, client: &Client) -> Result<Player> {
        let iframe_api = fetch(client, &format!("{ORIGIN}/iframe_api")).await?;
        let id = player_id(&iframe_api).context("no player version found")?;
        self.prepare(client, id.to_owned()).await
    }

    async fn prepare(&self, client: &Client, id: String) -> Result<Player> {
        let directory = self.directory.clone();
        let (id, prepared) = spawn_blocking(move || {
            let prepared = prepared(&directory, &id);
            (id, prepared)
        })
        .await?;
        if let Some(player) = prepared {
            return Ok(player);
        }
        let script = fetch(client, &format!("{ORIGIN}/s/player/{id}/{SCRIPT}")).await?;
        let signature_timestamp =
            signature_timestamp(&script).with_context(|| format!("player {id} has no timestamp"))?;
        let player = Player { signature_timestamp, id };
        let path = self.path(&player);
        let directory = self.directory.clone();
        let started = Instant::now();
        on_big_stack("solver-setup", move || {
            let solver = extract_solver(&script)?;
            fs::create_dir_all(&directory)?;
            remove_old(&directory);
            let partial = path.with_extension("partial");
            fs::write(&partial, solver)?;
            Ok(fs::rename(&partial, &path)?)
        })
        .await?;
        log::info!("prepared player {} in {:.1?}", player.id, started.elapsed());
        Ok(player)
    }

    fn path(&self, player: &Player) -> PathBuf {
        self.directory.join(format!("{}-{}.js", player.id, player.signature_timestamp))
    }

    // Answers in the order of `challenges`, which must come from a response made for `player`.
    pub async fn solve(&self, client: &Client, player: &Player, challenges: Vec<Challenge>) -> Result<Vec<String>> {
        if let Some(answers) = self.ask(player, challenges.clone()).await? {
            return answers;
        }
        let player = {
            let _guard = self.current.lock().await;
            self.prepare(client, player.id.clone()).await.context("preparing YouTube's player script again")?
        };
        self.ask(&player, challenges).await?.context("YouTube's player script doesn't load")?
    }

    async fn ask(&self, player: &Player, challenges: Vec<Challenge>) -> Result<Option<Result<Vec<String>>>> {
        let (reply, answer) = oneshot::channel();
        self.send(Job { solver: self.path(player), challenges, reply })?;
        answer.await.context("the solver stopped")
    }

    fn send(&self, mut job: Job) -> Result<()> {
        let mut worker = self.worker.lock();
        if let Some(running) = &*worker {
            match running.send(job) {
                Ok(()) => return Ok(()),
                Err(returned) => job = returned.0,
            }
        }
        let (sender, jobs) = channel();
        sender.send(job).ok().context("the solver stopped")?;
        thread::Builder::new().name("solver".into()).stack_size(STACK).spawn(move || work(&jobs))?;
        *worker = Some(sender);
        Ok(())
    }
}

fn work(jobs: &Receiver<Job>) {
    let mut loaded: Option<(PathBuf, Engine)> = None;
    loop {
        let next = match &loaded {
            Some(_) => jobs.recv_timeout(KEPT_LOADED),
            None => jobs.recv().map_err(Into::into),
        };
        let job = match next {
            Ok(job) => job,
            Err(RecvTimeoutError::Timeout) => {
                loaded = None;
                continue;
            }
            Err(RecvTimeoutError::Disconnected) => return,
        };
        if loaded.as_ref().is_none_or(|(path, _)| *path != job.solver) {
            let engine = fs::read_to_string(&job.solver).map_err(Into::into).and_then(|source| Engine::load(&source));
            match engine {
                Ok(engine) => loaded = Some((job.solver, engine)),
                Err(error) => {
                    log::warn!("a prepared player script doesn't load: {error:#}");
                    let _ = fs::remove_file(&job.solver);
                    let _ = job.reply.send(None);
                    continue;
                }
            }
        }
        if let Some((_, engine)) = &loaded {
            let answers = job.challenges.iter().map(|challenge| match challenge {
                Challenge::N(challenge) => engine.solve("n", challenge),
                Challenge::Signature(challenge) => engine.solve("sig", challenge),
            });
            let _ = job.reply.send(Some(answers.collect()));
        }
    }
}

fn prepared(directory: &Path, id: &str) -> Option<Player> {
    scripts(directory).iter().find_map(|path| {
        let timestamp = path.file_stem()?.to_str()?.strip_prefix(id)?.strip_prefix('-')?.parse().ok()?;
        Some(Player { signature_timestamp: timestamp, id: id.to_owned() })
    })
}

fn scripts(directory: &Path) -> Vec<PathBuf> {
    let entries = fs::read_dir(directory).into_iter().flatten().flatten();
    entries.map(|entry| entry.path()).filter(|path| path.extension().is_some_and(|kind| kind == "js")).collect()
}

fn remove_old(directory: &Path) {
    let mut scripts = scripts(directory);
    scripts.sort_by_key(|path| fs::metadata(path).and_then(|data| data.modified()).ok());
    for old in scripts.iter().rev().skip(KEPT_PLAYERS - 1) {
        if let Err(error) = fs::remove_file(old) {
            log::warn!("couldn't delete an old player script: {error}");
        }
    }
}

async fn on_big_stack<T: Send + 'static>(name: &str, run: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    let (reply, answer) = oneshot::channel();
    thread::Builder::new().name(name.into()).stack_size(STACK).spawn(move || reply.send(run()))?;
    answer.await.context("the solver crashed")?
}

async fn fetch(client: &Client, url: &str) -> Result<String> {
    Ok(client.get(url).timeout(DOWNLOAD_TIMEOUT).send().await?.error_for_status()?.text().await?)
}
