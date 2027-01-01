use std::fs::{File, create_dir_all, metadata, remove_file, rename};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use anyhow::{Context as _, Result, ensure};
use ferristube_voice_sys::MODEL;
use gpui::prelude::*;
use gpui::{App, Context, Entity, Global, Task};
use log::Level;
use reqwest::Client;
use sha2::{Digest, Sha256};
use tokio::task::AbortHandle;
use tokio::time::timeout;

use crate::backend::{Backend, unless_offline};
use crate::settings::Folders;

const PATIENCE: Duration = Duration::from_secs(30);
const LOOK_INTERVAL: Duration = Duration::from_millis(150);

// The file that voice search needs. It's only downloaded when someone asks for it.
pub struct VoiceModel {
    client: Client,
    pub file: PathBuf,
    pub stage: ModelStage,
    work: Option<Task<()>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelStage {
    Unknown,
    Missing,
    // How many bytes are there.
    Loading(u64),
    Failed,
    Ready,
}

struct Shared(Entity<VoiceModel>);

impl Global for Shared {}

// Ends the download with whatever waits for it.
struct Abort(AbortHandle);

impl Drop for Abort {
    fn drop(&mut self) {
        self.0.abort();
    }
}

// Goes away unless it becomes the file.
struct Partial(PathBuf);

impl Drop for Partial {
    fn drop(&mut self) {
        let _ = remove_file(&self.0);
    }
}

impl VoiceModel {
    pub fn start(client: &Client, cx: &mut App) {
        let file = cx.global::<Folders>().voice.join(MODEL.file);
        let client = client.clone();
        let this = cx.new(|cx| {
            let look = cx.background_spawn({
                let file = file.clone();
                async move { metadata(file).is_ok_and(|file| file.len() == MODEL.size) }
            });
            let work = cx.spawn(async move |this, cx| {
                let stage = if look.await { ModelStage::Ready } else { ModelStage::Missing };
                let _ = this.update(cx, |this: &mut Self, cx| this.enter(stage, cx));
            });
            Self { client, file, stage: ModelStage::Unknown, work: Some(work) }
        });
        cx.set_global(Shared(this));
    }

    pub fn of(cx: &App) -> Entity<Self> {
        cx.global::<Shared>().0.clone()
    }

    fn enter(&mut self, stage: ModelStage, cx: &mut Context<Self>) {
        if self.stage != stage {
            self.stage = stage;
            cx.notify();
            if !matches!(stage, ModelStage::Loading(_)) {
                // The settings show whether it's there.
                cx.refresh_windows();
            }
        }
    }

    pub fn download(&mut self, cx: &mut Context<Self>) {
        if matches!(self.stage, ModelStage::Loading(_) | ModelStage::Ready) {
            return;
        }
        let saved = Arc::new(AtomicU64::new(0));
        let loaded =
            cx.global::<Backend>().runtime.spawn(download(self.client.clone(), self.file.clone(), saved.clone()));
        let abort = Abort(loaded.abort_handle());
        self.work = Some(cx.spawn(async move |this, cx| {
            let _abort = abort;
            while !loaded.is_finished() {
                cx.background_executor().timer(LOOK_INTERVAL).await;
                let stage = ModelStage::Loading(saved.load(Ordering::Relaxed));
                let _ = this.update(cx, |this, cx| this.enter(stage, cx));
            }
            let stage = match loaded.await.context("a background task stopped").flatten() {
                Ok(()) => ModelStage::Ready,
                Err(error) => {
                    log::log!(unless_offline(&error, Level::Warn), "the file for voice search didn't load: {error:#}");
                    ModelStage::Failed
                }
            };
            let _ = this.update(cx, |this, cx| this.enter(stage, cx));
        }));
        self.enter(ModelStage::Loading(0), cx);
    }

    pub fn stop(&mut self, cx: &mut Context<Self>) {
        if matches!(self.stage, ModelStage::Loading(_)) {
            self.work = None;
            self.enter(ModelStage::Missing, cx);
        }
    }

    pub fn remove(&mut self, cx: &mut Context<Self>) {
        if self.stage != ModelStage::Ready {
            return;
        }
        self.enter(ModelStage::Missing, cx);
        let file = self.file.clone();
        cx.global::<Backend>().finish(async move { remove_file(file).context("removing the voice model") });
    }
}

async fn download(client: Client, file: PathBuf, saved: Arc<AtomicU64>) -> Result<()> {
    if let Some(folder) = file.parent() {
        create_dir_all(folder)?;
    }
    let partial = Partial(file.with_extension("partial"));
    save(&client, &partial.0, &saved).await.context("downloading the voice model")?;
    rename(&partial.0, &file).context("saving the voice model")
}

async fn save(client: &Client, path: &Path, saved: &AtomicU64) -> Result<()> {
    let response = timeout(PATIENCE, client.get(MODEL.url).send()).await??;
    let mut response = response.error_for_status()?;
    let mut file = File::create(path)?;
    let mut hash = Sha256::new();
    while let Some(part) = timeout(PATIENCE, response.chunk()).await?? {
        let size = saved.fetch_add(part.len() as u64, Ordering::Relaxed) + part.len() as u64;
        ensure!(size <= MODEL.size, "it's larger than it should be");
        hash.update(&part);
        file.write_all(&part)?;
    }
    let hash = format!("{:x}", hash.finalize());
    ensure!(hash == MODEL.sha256, "it isn't the right file: {hash}");
    // Otherwise a power cut can leave an empty file under the right name.
    file.sync_all()?;
    Ok(())
}
