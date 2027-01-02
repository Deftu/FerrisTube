use std::collections::HashMap;
use std::future::{Future, pending};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use anyhow::{Context, Result};
use ferristube_innertube::YouTube;
use futures::FutureExt;
use futures::future::BoxFuture;
use gpui::Global;
use gpui::http_client::http::HeaderValue;
use gpui::http_client::{AsyncBody, HttpClient, Request, Response, Url};
use reqwest::{Client, Error as RequestError};
use tokio::runtime::{Handle, Runtime};
use tokio::sync::{Mutex, RwLock};
use tokio::task::JoinHandle;
use tokio::time::timeout;

// The window is already gone by then, so this only has to be short enough to go unnoticed.
const LAST_WORK: Duration = Duration::from_secs(2);
const LAST_WRITES: Duration = Duration::from_secs(1);
const MAX_IMAGE_FILES: usize = 8 << 20;
const IMAGE_TIMEOUT: Duration = Duration::from_secs(20);

// Read-locked by work that the app waits for before it exits.
static UNFINISHED: RwLock<()> = RwLock::const_new(());

// Whoever waits for work that ends from here on is about to be gone too, and what went wrong with it is no news.
static IS_LEAVING: AtomicBool = AtomicBool::new(false);

pub fn is_leaving() -> bool {
    IS_LEAVING.load(Ordering::Relaxed)
}

async fn outcome<T>(task: JoinHandle<Result<T>>) -> Result<T> {
    let done = task.await;
    if is_leaving() {
        return pending().await;
    }
    done.context("a background task stopped")?
}

// Network and JavaScript work runs on tokio, away from the window's thread.
#[derive(Clone)]
pub struct Backend {
    pub runtime: Handle,
    pub youtube: Arc<YouTube>,
}

impl Global for Backend {}

impl Backend {
    pub fn run<T: Send + 'static, W: Future<Output = Result<T>> + Send + 'static>(
        &self,
        work: W,
    ) -> impl Future<Output = Result<T>> + use<T, W> {
        outcome(self.runtime.spawn(work))
    }

    pub fn run_blocking<T: Send + 'static, W: FnOnce() -> Result<T> + Send + 'static>(
        &self,
        work: W,
    ) -> impl Future<Output = Result<T>> + use<T, W> {
        let unfinished = UNFINISHED.try_read();
        let work = move || {
            let _unfinished = unfinished;
            work()
        };
        outcome(self.runtime.spawn_blocking(work))
    }

    pub fn forget(&self, work: impl Future<Output = Result<()>> + Send + 'static) {
        self.runtime.spawn(async move {
            if let Err(error) = work.await
                && !is_leaving()
            {
                log::warn!("something in the background failed: {error:#}");
            }
        });
    }

    // Like `forget`, for work that has to be done even if the app is about to exit.
    pub fn finish(&self, work: impl Future<Output = Result<()>> + Send + 'static) {
        let unfinished = UNFINISHED.try_read();
        self.forget(async move {
            let _unfinished = unfinished;
            work.await
        });
    }
}

// Dropping the runtime would wait for its blocking threads without a limit.
pub fn shut_down(runtime: Runtime) {
    if runtime.block_on(async { timeout(LAST_WORK, UNFINISHED.write()).await }).is_err() {
        log::warn!("some work wasn't finished before the exit");
    }
    IS_LEAVING.store(true, Ordering::Relaxed);
    runtime.shutdown_timeout(LAST_WRITES);
}

// Loads thumbnails and avatars for GPUI. Never signed in.
pub struct Images {
    pub runtime: Handle,
    pub client: Client,
}

static FILES: LazyLock<Mutex<Files>> = LazyLock::new(Mutex::default);

// The compressed files used last, so that scrolling back doesn't wait for the network.
#[derive(Default)]
struct Files {
    entries: HashMap<String, (Arc<[u8]>, u64)>,
    size: usize,
    uses: u64,
}

impl Files {
    fn get(&mut self, url: &str) -> Option<Arc<[u8]>> {
        self.uses += 1;
        let (file, last_use) = self.entries.get_mut(url)?;
        *last_use = self.uses;
        Some(file.clone())
    }

    fn insert(&mut self, url: String, file: Arc<[u8]>) {
        self.size += file.len();
        if let Some((replaced, _)) = self.entries.insert(url, (file, self.uses)) {
            self.size -= replaced.len();
        }
        while self.size > MAX_IMAGE_FILES {
            let oldest = self.entries.iter().min_by_key(|(_, (_, last_use))| *last_use).map(|(url, _)| url.clone());
            let Some((removed, _)) = oldest.and_then(|url| self.entries.remove(&url)) else { return };
            self.size -= removed.len();
        }
    }
}

impl HttpClient for Images {
    fn user_agent(&self) -> Option<&HeaderValue> {
        None
    }

    fn proxy(&self) -> Option<&Url> {
        None
    }

    fn send(&self, request: Request<AsyncBody>) -> BoxFuture<'static, Result<Response<AsyncBody>>> {
        let client = self.client.clone();
        let task = self.runtime.spawn(async move {
            let url = request.uri().to_string();
            let kept = FILES.lock().await.get(&url);
            if let Some(file) = kept {
                return Ok(Response::new(AsyncBody::from(file.to_vec())));
            }
            // The address says what somebody watches, so it stays out of the error and the log.
            let response = client.get(&url).timeout(IMAGE_TIMEOUT).send().await.map_err(RequestError::without_url)?;
            let status = response.status();
            let body = response.bytes().await.map_err(RequestError::without_url)?;
            if status.is_success() {
                FILES.lock().await.insert(url, Arc::from(&*body));
            }
            Ok(Response::builder().status(status.as_u16()).body(AsyncBody::from_bytes(body))?)
        });
        outcome(task).boxed()
    }
}
