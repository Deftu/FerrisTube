use ferristube_setup_sys::{Left, Stuck, Videos, Why};
use gpui::SharedString;

use crate::words::{Words, fill, path};

// What the window says about data that is on this computer, before something is deleted.
pub struct Choices {
    pub settings: Option<SharedString>,
    pub videos: Option<SharedString>,
    // Below the boxes.
    pub lines: Vec<SharedString>,
    // For somebody who installs it again.
    pub found: Option<SharedString>,
}

impl Choices {
    // Until the sizes are known, both are offered without them.
    pub fn unknown(words: &Words) -> Self {
        Self {
            settings: Some(words.delete_settings.into()),
            videos: Some(words.delete_videos.into()),
            lines: Vec::new(),
            found: None,
        }
    }

    pub fn new(left: &Left, words: &Words) -> Self {
        let sized = |text: &str, bytes| SharedString::from(fill(text, "size", &words.size(bytes)));
        let videos = here(left);
        let found = match (left.settings, videos) {
            (Some(settings), Some(videos)) => Some((words.found_both, settings.saturating_add(videos))),
            (Some(settings), None) => Some((words.found_settings, settings)),
            (None, Some(videos)) => Some((words.found_videos, videos)),
            (None, None) => None,
        };
        Self {
            settings: left.settings.map(|bytes| sized(words.delete_settings_size, bytes)),
            videos: videos.map(|bytes| sized(words.delete_videos_size, bytes)),
            lines: away(left, words).into_iter().chain(own(left, words)).collect(),
            found: found.map(|(text, bytes)| sized(text, bytes)),
        }
    }
}

// The bytes of the videos that can be deleted now.
pub fn here(left: &Left) -> Option<u64> {
    match left.videos {
        Some(Videos::Here(bytes)) => Some(bytes),
        _ => None,
    }
}

fn away(left: &Left, words: &Words) -> Option<SharedString> {
    let Some(Videos::DriveMissing(folder)) = &left.videos else { return None };
    let drive = folder.components().next().map(|drive| drive.as_os_str().display().to_string());
    Some(fill(words.videos_away, "drive", &drive.unwrap_or_default()).into())
}

fn own(left: &Left, words: &Words) -> Option<SharedString> {
    left.own.then(|| words.own_stays.into())
}

// After the program is gone: the sentence below the title, and the lines below that.
pub fn after(left: &Left, asked: Asked, words: &Words) -> (Option<SharedString>, Vec<SharedString>) {
    let mut lines = Vec::new();
    let is_stuck = !left.stuck.is_empty();
    // What was meant to go and is still here has a line of its own, with the reason.
    let settings = left.settings.filter(|_| !is_stuck || !asked.settings);
    let videos = here(left).filter(|_| !is_stuck || !asked.videos);
    let kept = match (settings, videos) {
        (Some(settings), Some(videos)) => {
            let text = fill(words.kept_both, "settings", &words.size(settings));
            Some(fill(&text, "videos", &words.size(videos)))
        }
        (Some(settings), None) => Some(fill(words.kept_settings, "size", &words.size(settings))),
        (None, Some(videos)) => Some(fill(words.kept_videos, "size", &words.size(videos))),
        (None, None) => None,
    };
    let kept = kept.map(SharedString::from);
    let text = if is_stuck {
        lines.extend(left.stuck.iter().map(|stuck| stuck_line(stuck, words)));
        lines.extend(kept);
        Some(words.stuck.into())
    } else if *left == Left::default() {
        Some(words.nothing_left.into())
    } else {
        kept
    };
    lines.extend(away(left, words));
    lines.extend(own(left, words));
    lines.extend(left.firewall.then(|| words.firewall_left.into()));
    (text, lines)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Asked {
    pub settings: bool,
    pub videos: bool,
}

fn stuck_line(stuck: &Stuck, words: &Words) -> SharedString {
    let text = match stuck.why {
        Why::Open => words.stuck_open,
        Why::DriveMissing => words.stuck_away,
        Why::Refused => words.stuck_refused,
        Why::LeadsElsewhere => words.stuck_link,
        Why::Other => words.stuck_other,
    };
    fill(&fill(text, "size", &words.size(stuck.bytes)), "place", &path(&stuck.place)).into()
}

pub fn question(settings: Option<u64>, videos: Option<u64>, words: &Words) -> SharedString {
    let text = match (settings, videos) {
        (Some(_), Some(videos)) => fill(words.ask_both, "size", &words.size(videos)),
        (None, Some(videos)) => fill(words.ask_videos, "size", &words.size(videos)),
        _ => words.ask_settings.into(),
    };
    text.into()
}
