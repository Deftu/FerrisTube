use std::fs::{create_dir_all, remove_dir_all};
use std::path::PathBuf;
use std::time::Duration;

use anyhow::{Context as _, Result};
use ferristube_downloads::{ExportKind, ExportProgress, ExportTarget, VideoId};
use ferristube_phone_sys::{save_to_gallery, tidy_gallery};
use ferristube_text::{self as text, Text};
use futures::future::{Either, select};
use gpui::{App, Context, SharedString, Task};

use super::{DownloadEvent, DownloadList};
use crate::Phone;

// The file is put together here, before it's copied to where other apps see it.
const FOLDER: &str = "exports";
const TICK: Duration = Duration::from_millis(250);

// A download on its way into the phone's own folders.
pub struct Export {
    progress: ExportProgress,
    pub text: SharedString,
    percent: Option<u32>,
    work: Task<()>,
}

impl Export {
    // Never 100 before it's done. Returns whether that's another number than before.
    fn write(&mut self) -> bool {
        let percent = ((self.progress.fraction() * 100.0) as u32).min(99);
        let is_new = self.percent.replace(percent) != Some(percent);
        if is_new {
            self.text = text::phone_downloads::saving_part(&percent.to_string()).into();
        }
        is_new
    }

    pub fn cancel(&self) {
        self.progress.cancel();
    }

    pub async fn ended(self) {
        self.cancel();
        self.work.await;
    }
}

fn folder(cx: &App) -> PathBuf {
    cx.global::<Phone>().folders.cache.join(FOLDER)
}

impl DownloadList {
    // What is left of the last time, if the app was ended while it saved something.
    pub(super) fn tidy_exports(&self, cx: &Context<Self>) {
        let folder = folder(cx);
        let work = self.backend.run_blocking(move || {
            if folder.exists() {
                remove_dir_all(&folder).context("emptying the folder for exports")?;
            }
            tidy_gallery().context("tidying the phone's folders")
        });
        self.backend.forget(work);
    }

    pub fn export_of(&self, id: VideoId) -> Option<&Export> {
        self.exports.get(&id)
    }

    // To where the phone keeps videos, or only the sound to where it keeps music.
    pub(super) fn export(&mut self, id: VideoId, kind: ExportKind, cx: &mut Context<Self>) {
        if self.exports.contains_key(&id) {
            return;
        }
        let folder = folder(cx).join(id.as_str());
        let (saved, disk) = (self.downloads.saved(id), self.disk.clone());
        let downloads = self.downloads.clone();
        let progress = ExportProgress::default();
        let shown = progress.clone();
        let work = self.backend.run({
            let folder = folder.clone();
            async move {
                let saved = saved.await?;
                let is_video = kind != ExportKind::Audio && saved.video.is_some();
                let name = saved.file_name(kind);
                let path = folder.join(&name);
                create_dir_all(&folder)?;
                // It's there twice for a moment.
                let free = (disk.free)(&folder)?;
                if free < 2 * saved.size + disk.kept_free {
                    return Ok(Err(text::phone_downloads::NO_SPACE));
                }
                let target = ExportTarget { path: path.clone(), kind, overwrite: true, with_details: false };
                downloads.export_as(id, target, &progress).await?;
                Ok(Ok(tokio::task::spawn_blocking(move || save_to_gallery(&path, &name, is_video)).await??))
            }
        });
        let work = self.finish_export(id, folder, work, cx);
        self.exports.insert(
            id,
            Export { progress: shown, text: text::phone_downloads::SAVING.get().into(), percent: None, work },
        );
        self.tell_phone(cx);
        cx.notify();
    }

    fn finish_export(
        &self,
        id: VideoId,
        folder: PathBuf,
        work: impl Future<Output = Result<Result<&'static str, Text>>> + 'static,
        cx: &Context<Self>,
    ) -> Task<()> {
        let backend = self.backend.clone();
        cx.spawn(async move |this, cx| {
            let mut work = Box::pin(work);
            let result = loop {
                let tick = cx.background_executor().timer(TICK);
                work = match select(work, tick).await {
                    Either::Left((result, _)) => break result,
                    Either::Right((_, work)) => work,
                };
                let ticked = this.update(cx, |this, cx| {
                    if this.exports.get_mut(&id).is_some_and(Export::write) {
                        cx.notify();
                    }
                });
                if ticked.is_err() {
                    return;
                }
            };
            let tidied = backend.run_blocking(move || Ok(remove_dir_all(folder)?)).await;
            let _ = tidied.inspect_err(|error| log::warn!("a part of an export stays: {error:#}"));
            let _ = this.update(cx, |this, cx| {
                let is_wanted = this.exports.remove(&id).is_some();
                let text: SharedString = match result {
                    Ok(Ok(place)) => text::phone_downloads::saved_to(place).into(),
                    Ok(Err(problem)) => problem.get().into(),
                    Err(error) => {
                        log::warn!("a download wasn't saved as a file: {error:#}");
                        text::phone_downloads::NOT_SAVED.get().into()
                    }
                };
                if is_wanted {
                    cx.emit(DownloadEvent::Say(text));
                }
                this.tell_phone(cx);
                cx.notify();
            });
        })
    }
}
