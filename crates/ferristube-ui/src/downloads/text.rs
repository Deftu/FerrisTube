use ferristube_downloads::Item;
use gpui::SharedString;
use jiff::Timestamp;
use jiff::tz::TimeZone;

// For a video whose title YouTube hasn't told yet.
pub const UNTITLED: &str = "Untitled video";

// `is_better` is whether to take the one of other viewers.
pub fn title(item: &Item, is_better: bool) -> String {
    match item.info.better_title.as_ref().filter(|_| is_better) {
        _ if item.title.is_empty() => UNTITLED.to_owned(),
        Some(better) => better.clone(),
        None => item.title.clone(),
    }
}

// About one that finished at `at`.
pub fn saved_facts(item: &Item, at: Timestamp) -> String {
    let quality = item.quality.as_deref().unwrap_or("Audio only");
    let date = at.to_zoned_datetime(TimeZone::system()).strftime("%b %-d, %Y");
    format!("{quality} • {} • {date}", megabytes(item.saved))
}

pub fn length(seconds: f64) -> SharedString {
    let seconds = seconds.max(0.0) as u64;
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 { format!("{hours}:{minutes:02}:{seconds:02}") } else { format!("{minutes}:{seconds:02}") }.into()
}

pub fn megabytes(bytes: u64) -> String {
    const MEGABYTE: f64 = 1024.0 * 1024.0;
    let size = bytes as f64 / MEGABYTE;
    match size {
        _ if size >= 1024.0 => format!("{:.1} GB", size / 1024.0),
        _ if size >= 10.0 => format!("{size:.0} MB"),
        _ => format!("{size:.1} MB"),
    }
}
