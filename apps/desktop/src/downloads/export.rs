use std::path::{Path, PathBuf};
use std::time::Duration;

use directories::UserDirs;
use ferristube_downloads::{ExportKind, ExportProgress, ExportTarget, Exported, VideoId};
use futures::future::{Either, select};
use gpui::{Context, Task};

use super::{DownloadList, Told};
use crate::settings::Settings;

const TICK: Duration = Duration::from_millis(250);

// A download on its way into a file.
pub struct Export {
    progress: ExportProgress,
    work: Task<()>,
}

impl Export {
    pub fn percent(&self) -> u32 {
        (self.progress.fraction() * 100.0) as u32
    }

    pub fn cancel(&self) {
        self.progress.cancel();
    }

    // Until then it reads the download's files, which Windows doesn't delete under it.
    pub async fn ended(self) {
        self.cancel();
        self.work.await;
    }
}

impl DownloadList {
    pub fn export_of(&self, id: VideoId) -> Option<&Export> {
        self.exports.get(&id)
    }

    // Asks where to.
    pub fn ask_to_export(&mut self, id: VideoId, kind: ExportKind, cx: &mut Context<Self>) {
        if self.exports.contains_key(&id) {
            return;
        }
        let saved = self.downloads.saved(id);
        cx.spawn(async move |this, cx| {
            let saved = match saved.await {
                Ok(saved) => saved,
                Err(problem) => {
                    let _ = this.update(cx, |this, cx| this.tell(&problem, cx));
                    return;
                }
            };
            let name = saved.file_name(kind);
            let asked = this.update(cx, |this, cx| {
                let folder = this.export_folder.clone().or_else(videos).unwrap_or_default();
                cx.prompt_for_new_path(&folder, Some(&name))
            });
            let Ok(asked) = asked else { return };
            match asked.await {
                Ok(Ok(Some(path))) => {
                    let wanted = kind.extension(&saved);
                    let has_extension = path.extension().is_some_and(|found| found.eq_ignore_ascii_case(wanted));
                    let path = if has_extension { path } else { path.with_added_extension(wanted) };
                    // The dialog has only asked about replacing a file with the name that was typed.
                    let _ = this.update(cx, |this, cx| this.export(id, kind, path, has_extension, cx));
                }
                Ok(Err(error)) => {
                    log::error!("asking where to save a download: {error:#}");
                    let _ = this.update(cx, |_, cx| cx.emit(Told("The file wasn't saved. Try again.".into())));
                }
                _ => {}
            }
        })
        .detach();
    }

    pub fn export(&mut self, id: VideoId, kind: ExportKind, path: PathBuf, overwrite: bool, cx: &mut Context<Self>) {
        self.export_folder = path.parent().map(Path::to_owned);
        let (progress, mut work) = {
            let with_details = cx.global::<Settings>().downloads.exports_details;
            let target = ExportTarget { path, kind, overwrite, with_details };
            let (progress, work) = self.downloads.export(id, target);
            (progress, Box::pin(work))
        };
        let work = cx.spawn(async move |this, cx| {
            let result = loop {
                let tick = cx.background_executor().timer(TICK);
                work = match select(work, tick).await {
                    Either::Left((result, _)) => break result,
                    Either::Right((_, work)) => work,
                };
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    return;
                }
            };
            let _ = this.update(cx, |this, cx| {
                this.exports.remove(&id);
                match result {
                    Ok(Exported { path, problem }) => {
                        let name = path.file_name().unwrap_or_default().to_string_lossy();
                        let text = match problem {
                            Some(problem) => format!("Saved as {name}. {problem}"),
                            None => format!("Saved as {name}"),
                        };
                        cx.emit(Told(text.into()));
                    }
                    Err(problem) => this.tell(&problem, cx),
                }
                cx.notify();
            });
        });
        self.exports.insert(id, Export { progress, work });
        cx.notify();
    }
}

fn videos() -> Option<PathBuf> {
    let folders = UserDirs::new()?;
    folders.video_dir().or_else(|| folders.download_dir()).map(Path::to_owned)
}
