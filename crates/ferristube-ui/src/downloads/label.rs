use ferristube_backend::downloads::percent;
use ferristube_downloads::{Item, State};
use gpui::SharedString;

use crate::icons::Icon;

// What a button for a video says, with its download if there is one.
pub fn label(item: Option<&Item>) -> (Icon, SharedString) {
    let Some(item) = item else { return (Icon::Download, "Download".into()) };
    match &item.state {
        State::Finished(_) => (Icon::DownloadDone, "Downloaded".into()),
        State::Waiting => (Icon::Download, "Waiting".into()),
        State::Paused(_) => (Icon::Pause, "Paused".into()),
        State::Failed(_) => (Icon::Download, "Download".into()),
        State::Downloading { .. } => (Icon::Download, format!("{}%", percent(item)).into()),
    }
}

pub fn menu_label(item: Option<&Item>) -> (Icon, SharedString) {
    let (icon, label) = label(item);
    (icon, if label.ends_with('%') { format!("Downloading ({label})").into() } else { label })
}
