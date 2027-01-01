use std::fs::{remove_file, write};

use anyhow::{Context as _, Result};
use ferristube_log::report;
use ferristube_phone_sys::save_file;
use gpui::{App, AppContext, Task};
use jiff::ZonedDateTime;

use crate::Phone;

pub const ISSUES: &str = "https://github.com/Deftu/FerrisTube/issues/new/choose";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Saved {
    Yes,
    // The person has changed their mind.
    No,
    Failed,
}

// The phone asks where to put the report. Without `keeps_ids`, it leaves out what "Detailed logging" knows about videos.
pub fn save_report(keeps_ids: bool, cx: &App) -> Task<Saved> {
    let folders = cx.global::<Phone>().folders.clone();
    let name = format!("FerrisTube report {}.txt", ZonedDateTime::now().date());
    let file = folders.cache.join(&name);
    cx.background_spawn(async move {
        let save = async || -> Result<bool> {
            let text =
                report(&folders.logs(), env!("CARGO_PKG_VERSION"), &[], keeps_ids).context("reading the logs")?;
            write(&file, text).context("writing the file")?;
            save_file(&file, &name).await.context("nobody answered")?
        };
        let saved = save().await;
        let _ = remove_file(&file);
        match saved {
            Ok(true) => Saved::Yes,
            Ok(false) => Saved::No,
            Err(error) => {
                log::error!("a report wasn't saved: {error:#}");
                Saved::Failed
            }
        }
    })
}
