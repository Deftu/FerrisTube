use std::fs::write;
use std::path::PathBuf;

use anyhow::{Context as _, Result};
use directories::UserDirs;
use ferristube_log::report;
use gpui::{App, AppContext, Task};
use jiff::ZonedDateTime;

use crate::settings::Folders;

pub const ISSUES: &str = "https://github.com/Deftu/FerrisTube/issues/new/choose";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Saved {
    Yes,
    // The person has changed their mind.
    No,
    Failed,
}

// Asks where to put the report. Without `keeps_ids`, it leaves out what "Detailed logging" knows about videos.
pub fn save_report(keeps_ids: bool, cx: &App) -> Task<Saved> {
    let folder = UserDirs::new().and_then(|user| Some(user.document_dir()?.to_owned())).unwrap_or_default();
    let name = format!("FerrisTube report {}.txt", ZonedDateTime::now().date());
    let asked = cx.prompt_for_new_path(&folder, Some(&name));
    cx.spawn(async move |cx| match asked.await {
        Ok(Ok(Some(path))) => cx.update(|cx| save_report_to(path, keeps_ids, cx)).await,
        Ok(Err(error)) => {
            log::error!("asking where to save a report: {error:#}");
            Saved::Failed
        }
        _ => Saved::No,
    })
}

pub fn save_report_to(path: PathBuf, keeps_ids: bool, cx: &App) -> Task<Saved> {
    let folders = cx.global::<Folders>();
    // The setup of an update writes its own.
    let (logs, setup) = (folders.logs.clone(), folders.cache.join("updates").join("setup.log"));
    cx.background_spawn(async move {
        let save = || -> Result<()> {
            let text = report(&logs, env!("CARGO_PKG_VERSION"), &[setup], keeps_ids).context("reading the logs")?;
            write(path, text).context("writing the file")
        };
        match save() {
            Ok(()) => Saved::Yes,
            Err(error) => {
                log::error!("a report wasn't saved: {error:#}");
                Saved::Failed
            }
        }
    })
}
