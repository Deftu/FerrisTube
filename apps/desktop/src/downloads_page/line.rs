use std::cmp::Ordering;
use std::sync::Arc;

use ferristube_backend::downloads::percent;
use ferristube_downloads::{Damaged, Info, Item, ProblemKind, State, VideoId};
use ferristube_ui::downloads::{length, megabytes, saved_facts, title};
use gpui::SharedString;
use jiff::Timestamp;
use jiff::civil::Date;

use crate::motion::Transition;

pub const ROW: f32 = 92.0;
pub const HEADING: f32 = 48.0;

// A row of the page, or the title above some.
pub struct Line {
    pub entry: Entry,
    // From the top of the list, in pixels.
    pub top: Transition,
}

#[derive(Clone)]
pub enum Entry {
    Heading(&'static str),
    Item(Arc<ItemText>),
    Damaged(Arc<DamagedText>),
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Key {
    Heading(&'static str),
    Video(VideoId),
}

pub struct ItemText {
    pub item: Arc<Item>,
    pub title: SharedString,
    pub channel: SharedString,
    pub length: SharedString,
    pub facts: SharedString,
    // What isn't in the download, although it was wanted.
    pub missing: Option<SharedString>,
    title_key: String,
    channel_key: String,
    details_key: Arc<str>,
}

pub struct DamagedText {
    pub damaged: Damaged,
    pub title: SharedString,
    pub message: SharedString,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Sort {
    Newest,
    Oldest,
    NewestVideo,
    OldestVideo,
    Title,
    Channel,
    Longest,
    Shortest,
    MostViews,
    Largest,
}

impl Entry {
    pub fn key(&self) -> Key {
        match self {
            Self::Heading(name) => Key::Heading(name),
            Self::Item(text) => Key::Video(text.item.id),
            Self::Damaged(text) => Key::Video(text.damaged.id),
        }
    }

    pub fn height(&self) -> f32 {
        if matches!(self, Self::Heading(_)) { HEADING } else { ROW }
    }
}

impl ItemText {
    // `old` is the same download as it was before. `is_better` is whether to take the title of other viewers.
    pub fn new(item: Arc<Item>, old: Option<&Self>, is_better: bool) -> Self {
        let title = title(&item, is_better);
        let missing = &item.missing;
        let known = old.filter(|old| old.item.info == item.info).map(|old| old.details_key.clone());
        Self {
            title_key: format!("{title}\n{}", item.title).to_lowercase(),
            details_key: known.unwrap_or_else(|| details_key(&item.info)),
            channel_key: item.channel.to_lowercase(),
            title: title.into(),
            channel: item.channel.clone().into(),
            length: length(item.duration),
            facts: facts(&item).into(),
            missing: (!missing.is_empty()).then(|| format!("Didn't load: {}", missing.join(", ")).into()),
            item,
        }
    }

    pub fn is_finished(&self) -> bool {
        matches!(self.item.state, State::Finished(_))
    }

    // Every word has to be there. They are in lowercase.
    pub fn has(&self, words: &[&str]) -> bool {
        let keys = [&*self.title_key, &*self.channel_key, &*self.details_key];
        words.iter().all(|word| keys.iter().any(|key| key.contains(word)))
    }

    fn finished(&self) -> Timestamp {
        match self.item.state {
            State::Finished(at) => at,
            _ => self.item.added,
        }
    }
}

impl DamagedText {
    pub fn new(damaged: Damaged) -> Self {
        let message = damaged.problem.message.clone().into();
        Self { title: format!("Video {}", damaged.id).into(), message, damaged }
    }

    // A newer version of the app can still open it.
    pub fn can_replace(&self) -> bool {
        self.damaged.problem.kind != ProblemKind::NewerVersion
    }
}

impl Sort {
    pub const ALL: [Self; 10] = [
        Self::Newest,
        Self::Oldest,
        Self::NewestVideo,
        Self::OldestVideo,
        Self::Title,
        Self::Channel,
        Self::Longest,
        Self::Shortest,
        Self::MostViews,
        Self::Largest,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Newest => "Last downloaded",
            Self::Oldest => "First downloaded",
            Self::NewestVideo => "Newest videos",
            Self::OldestVideo => "Oldest videos",
            Self::Title => "Title",
            Self::Channel => "Channel",
            Self::Longest => "Longest first",
            Self::Shortest => "Shortest first",
            Self::MostViews => "Most views",
            Self::Largest => "Largest first",
        }
    }

    pub fn apply(self, items: &mut [Arc<ItemText>]) {
        items.sort_by(|a, b| match self {
            Self::Newest => b.finished().cmp(&a.finished()),
            Self::Oldest => a.finished().cmp(&b.finished()),
            Self::NewestVideo => by_day(a, b, |a, b| b.cmp(a)),
            Self::OldestVideo => by_day(a, b, |a, b| a.cmp(b)),
            Self::Title => a.title_key.cmp(&b.title_key),
            Self::Channel => a.channel_key.cmp(&b.channel_key).then_with(|| a.title_key.cmp(&b.title_key)),
            Self::Longest => b.item.duration.total_cmp(&a.item.duration),
            Self::Shortest => a.item.duration.total_cmp(&b.item.duration),
            Self::MostViews => b.item.info.view_count.cmp(&a.item.info.view_count),
            Self::Largest => b.item.saved.cmp(&a.item.saved),
        });
    }
}

// Without a date, it comes last either way.
fn by_day(a: &ItemText, b: &ItemText, order: fn(&Date, &Date) -> Ordering) -> Ordering {
    match (&a.item.info.published, &b.item.info.published) {
        (Some(a), Some(b)) => order(a, b),
        (a, b) => b.is_some().cmp(&a.is_some()),
    }
}

fn details_key(info: &Info) -> Arc<str> {
    let channels = info.channels.iter().flat_map(|channel| [Some(&channel.name), channel.handle.as_ref()]);
    let texts = [&info.description.text, &info.hashtags.text].into_iter().chain(channels.flatten());
    texts.map(|text| text.to_lowercase()).collect::<Vec<_>>().join("\n").into()
}

fn facts(item: &Item) -> String {
    let progress = || item.size.map(|size| format!("{} of {}", megabytes(item.saved), megabytes(size)));
    let join = |first: &str| progress().map_or_else(|| first.to_owned(), |progress| format!("{first} • {progress}"));
    match &item.state {
        State::Waiting if item.saved == 0 => "Waiting".into(),
        State::Waiting => join("Waiting"),
        State::Downloading { .. } if item.size.is_none() => "Getting ready...".into(),
        State::Downloading { speed: 0 } => join(&format!("{}%", percent(item))),
        State::Downloading { speed } => {
            format!("{} • {}/s", join(&format!("{}%", percent(item))), megabytes(*speed))
        }
        State::Paused(None) => join("Paused"),
        State::Paused(Some(problem)) => format!("Paused. {}", problem.message),
        State::Failed(problem) => problem.message.clone(),
        State::Finished(at) => saved_facts(item, *at),
    }
}
