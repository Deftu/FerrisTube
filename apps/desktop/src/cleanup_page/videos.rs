use std::cmp::Reverse;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use ferristube_account::Identity;
use ferristube_innertube::{EditFailure, SavedEntry, SavedVideo, YouTube};
use futures::FutureExt;
use futures::future::BoxFuture;
use gpui::prelude::*;
use gpui::{App, Context, Div, FontWeight, SharedString, div, px};
use jiff::civil::Date;
use jiff::{ToSpan, ZonedDateTime};

use super::cleaner::Cleaner;
use super::kind::{Change, Found, Kind};
use super::list_name::{ListName, duration, grouped};
use super::menu::{Chip, Entry};
use super::table::Table;
use crate::cards::{Subject, VIDEO_ASPECT, VideoCard};
use crate::library::on_library_change;
use crate::theme::Theme;

const THUMBNAIL: f32 = 112.0;
// YouTube counts a video as watched before its very end too.
const WATCHED: f32 = 0.9;

// Watch later, and how it's sorted and filtered.
pub struct Videos {
    sort: Sort,
    progress: Progress,
    // In years.
    older_than: Option<i32>,
    length: Length,
    channel: Option<(SharedString, SharedString)>,
    // Only as many as fit in this many minutes.
    fits_in: Option<u32>,
    // Which of the fitting ones to start picking at, for other picks than the last ones.
    first_pick: usize,
}

pub struct Video {
    card: VideoCard,
    subject: Subject,
    entry: SavedEntry,
    seconds: Option<u32>,
    published: Option<Date>,
    is_unavailable: bool,
    line: SharedString,
    // What the text filter looks through.
    lowercase: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Sort {
    Added,
    AddedReversed,
    Newest,
    Oldest,
    Longest,
    Shortest,
    Channel,
}

const SORTS: [(Sort, &str); 7] = [
    (Sort::Added, "Order in the list"),
    (Sort::AddedReversed, "Order in the list, reversed"),
    (Sort::Newest, "Date published (newest)"),
    (Sort::Oldest, "Date published (oldest)"),
    (Sort::Longest, "Longest"),
    (Sort::Shortest, "Shortest"),
    (Sort::Channel, "Channel"),
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Progress {
    Any,
    Watched,
    Started,
    Unwatched,
    Unavailable,
}

const PROGRESSES: [(Progress, &str); 5] = [
    (Progress::Any, "All videos"),
    (Progress::Watched, "Watched"),
    (Progress::Started, "Started, not finished"),
    (Progress::Unwatched, "Not started"),
    (Progress::Unavailable, "Not available anymore"),
];

const AGES: [(Option<i32>, &str); 6] = [
    (None, "Any age"),
    (Some(1), "Over 1 year old"),
    (Some(2), "Over 2 years old"),
    (Some(3), "Over 3 years old"),
    (Some(5), "Over 5 years old"),
    (Some(10), "Over 10 years old"),
];

// In minutes.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Length {
    Any,
    Under(u32),
    Over(u32),
}

const LENGTHS: [(Length, &str); 7] = [
    (Length::Any, "Any length"),
    (Length::Under(5), "Under 5 minutes"),
    (Length::Under(10), "Under 10 minutes"),
    (Length::Under(20), "Under 20 minutes"),
    (Length::Over(20), "Over 20 minutes"),
    (Length::Over(60), "Over 1 hour"),
    (Length::Over(120), "Over 2 hours"),
];

const FITS: [(Option<u32>, &str); 4] = [
    (None, "Any time"),
    (Some(15), "Fits in 15 minutes"),
    (Some(30), "Fits in 30 minutes"),
    (Some(60), "Fits in 1 hour"),
];

impl Video {
    fn progress(&self) -> f32 {
        self.card.thumbnail.progress.unwrap_or(0.0)
    }

    // What is left of it to watch.
    fn seconds_left(&self) -> Option<u32> {
        let is_open = !self.is_unavailable && self.progress() < WATCHED;
        self.seconds.filter(|_| is_open).map(|seconds| (seconds as f32 * (1.0 - self.progress())) as u32)
    }

    fn channel(&self) -> &str {
        self.card.channel.as_deref().unwrap_or_default()
    }
}

impl Videos {
    fn matches(&self, video: &Video, words: &[String], today: Date) -> bool {
        let is_right_progress = match self.progress {
            Progress::Any => true,
            Progress::Watched => video.progress() >= WATCHED,
            Progress::Started => video.progress() > 0.0 && video.progress() < WATCHED,
            Progress::Unwatched => video.progress() == 0.0 && !video.is_unavailable,
            Progress::Unavailable => video.is_unavailable,
        };
        let is_right_length = match self.length {
            Length::Any => true,
            Length::Under(minutes) => video.seconds.is_some_and(|seconds| seconds < minutes * 60),
            Length::Over(minutes) => video.seconds.is_some_and(|seconds| seconds > minutes * 60),
        };
        let is_old_enough = self.older_than.is_none_or(|years| {
            let limit = today.checked_sub(years.years()).unwrap_or(today);
            video.published.is_some_and(|published| published <= limit)
        });
        let is_right_channel = self.channel.as_ref().is_none_or(|(id, _)| video.card.channel_id.as_ref() == Some(id));
        is_right_progress
            && is_right_length
            && is_old_enough
            && is_right_channel
            && words.iter().all(|word| video.lowercase.contains(word))
    }

    // Goes down the list and takes every video that still fits.
    fn pick(&self, places: Vec<usize>, table: &Table<Video>, minutes: u32) -> Vec<usize> {
        let mut places: Vec<_> = places
            .into_iter()
            .filter_map(|place| Some((place, table.lines[place].row.seconds_left()?)))
            .filter(|(_, seconds)| *seconds > 0 && *seconds <= minutes * 60)
            .collect();
        let first = self.first_pick % places.len().max(1);
        places.rotate_left(first);
        let mut left = minutes * 60;
        places.retain(|(_, seconds)| {
            let fits = *seconds <= left;
            left -= if fits { *seconds } else { 0 };
            fits
        });
        places.into_iter().map(|(place, _)| place).collect()
    }
}

impl Kind for Videos {
    const LIST: ListName = ListName::WatchLater;
    const ROW_HEIGHT: f32 = 80.0;
    const FILTER_HINT: &'static str = "Filter by title or channel";
    const BATCH: usize = 50;
    const PAUSE: Duration = Duration::from_millis(1500);
    type Found = SavedVideo;
    type Row = Video;
    type Key = SavedEntry;

    fn new() -> Self {
        Self {
            sort: Sort::Added,
            progress: Progress::Any,
            older_than: None,
            length: Length::Any,
            channel: None,
            fits_in: None,
            first_pick: 0,
        }
    }

    fn load(youtube: Arc<YouTube>, who: Identity, token: Option<String>) -> BoxFuture<'static, Found<SavedVideo>> {
        async move {
            let page = youtube.saved_videos(&who, token.as_deref()).await?;
            Ok((page.videos, page.next))
        }
        .boxed()
    }

    fn row(&self, found: SavedVideo) -> Video {
        let card = VideoCard::from(found.video).on_page();
        let parts = [card.channel.clone(), card.details.clone()];
        let parts: Vec<_> = parts.iter().flatten().map(AsRef::as_ref).collect();
        Video {
            subject: card.subject(Some("WL".into())),
            line: parts.join(" • ").into(),
            lowercase: format!("{} {}", card.title, card.channel.as_deref().unwrap_or_default()).to_lowercase(),
            card,
            entry: found.entry,
            seconds: found.seconds,
            published: found.published,
            is_unavailable: found.is_unavailable,
        }
    }

    fn remove(youtube: Arc<YouTube>, who: Identity, keys: Vec<SavedEntry>) -> Change {
        async move { youtube.remove_saved(&who, &keys).await }.boxed()
    }

    fn put_back(youtube: Arc<YouTube>, who: Identity, ids: Vec<String>) -> Change {
        async move { youtube.put_back_saved(&who, &ids).await }.boxed()
    }

    fn report(_: Vec<SharedString>, _: bool, _: &Result<(), EditFailure>, cx: &mut App) {
        on_library_change(cx);
    }

    fn id(row: &Video) -> &str {
        &row.card.video_id
    }

    fn key(row: &Video) -> SavedEntry {
        row.entry.clone()
    }

    fn name(row: &Video) -> &SharedString {
        &row.card.title
    }

    fn subject(row: &Video) -> &Subject {
        &row.subject
    }

    fn can_return(row: &Video) -> bool {
        !row.is_unavailable
    }

    fn arrange(&mut self, table: &Table<Video>, words: &[String]) -> Vec<usize> {
        let today = ZonedDateTime::now().date();
        let row = |place: &usize| &table.lines[*place].row;
        let mut places: Vec<_> =
            (0..table.lines.len()).filter(|place| self.matches(row(place), words, today)).collect();
        // What isn't known goes last.
        match self.sort {
            Sort::Added => {}
            Sort::AddedReversed => places.reverse(),
            Sort::Newest => places.sort_by_key(|place| Reverse(row(place).published)),
            Sort::Oldest => places.sort_by_key(|place| row(place).published.unwrap_or(Date::MAX)),
            Sort::Longest => places.sort_by_key(|place| Reverse(row(place).seconds)),
            Sort::Shortest => places.sort_by_key(|place| row(place).seconds.unwrap_or(u32::MAX)),
            Sort::Channel => places.sort_by_cached_key(|place| {
                let name = row(place).channel().to_lowercase();
                (name.is_empty(), name)
            }),
        }
        match self.fits_in {
            Some(minutes) => self.pick(places, table, minutes),
            None => places,
        }
    }

    fn chips(&self) -> Vec<Chip> {
        let channel = self.channel.as_ref().map_or("Any channel".into(), |(_, name)| name.clone());
        vec![
            chip("sort", &SORTS, self.sort, Sort::Added),
            chip("progress", &PROGRESSES, self.progress, Progress::Any),
            chip("age", &AGES, self.older_than, None),
            chip("length", &LENGTHS, self.length, Length::Any),
            Chip { id: "channel", label: channel, is_set: self.channel.is_some() },
            chip("fits", &FITS, self.fits_in, None),
        ]
    }

    fn entries(&self, chip: &'static str, table: &Table<Video>) -> Vec<Entry<Self>> {
        match chip {
            "sort" => entries(&SORTS, self.sort, |this, sort| this.sort = sort),
            "progress" => entries(&PROGRESSES, self.progress, |this, progress| this.progress = progress),
            "age" => entries(&AGES, self.older_than, |this, years| this.older_than = years),
            "length" => entries(&LENGTHS, self.length, |this, length| this.length = length),
            "fits" => {
                let mut entries = entries(&FITS, self.fits_in, |this: &mut Self, minutes| {
                    this.fits_in = minutes;
                    this.first_pick = 0;
                });
                if self.fits_in.is_some() {
                    entries.push(Entry::new("Pick other videos", false, |this: &mut Self| this.first_pick += 1));
                }
                entries
            }
            _ => self.channels(table),
        }
    }

    fn summary(&self, table: &Table<Video>) -> String {
        let (all, shown) = (table.lines.len(), table.len());
        let time = |seconds: u64| if seconds > 0 { format!(", {}", duration(seconds)) } else { String::new() };
        if self.fits_in.is_some() {
            let left: u64 = table.shown().filter_map(Video::seconds_left).map(u64::from).sum();
            return format!("{}{} to watch", ListName::WatchLater.count(shown), time(left));
        }
        let seconds: u64 = table.shown().filter_map(|video| video.seconds).map(u64::from).sum();
        if shown == all {
            format!("{}{}", ListName::WatchLater.count(all), time(seconds))
        } else {
            format!("{} of {}{}", grouped(shown), ListName::WatchLater.count(all), time(seconds))
        }
    }

    fn selection(table: &Table<Video>) -> String {
        let seconds: u64 = table.selected().filter_map(|video| video.seconds).map(u64::from).sum();
        let time = if seconds > 0 { format!(", {}", duration(seconds)) } else { String::new() };
        format!("{} selected{time}", grouped(table.selected_count()))
    }

    fn render_row(&self, row: &Video, theme: &Theme, cx: &Context<Cleaner<Self>>) -> Div {
        let (title, image) = row.card.look(cx);
        let height = THUMBNAIL / VIDEO_ASPECT;
        div()
            .flex()
            .items_center()
            .gap_4()
            .child(row.card.thumbnail.view_of(image, THUMBNAIL, height, theme))
            .child(
                div().flex_1().min_w_0().child(div().truncate().font_weight(FontWeight::MEDIUM).child(title)).child(
                    div()
                        .truncate()
                        .text_size(px(12.0))
                        .line_height(px(18.0))
                        .text_color(theme.text_secondary)
                        .child(row.line.clone()),
                ),
            )
            .when(row.is_unavailable, |line| {
                let label = div().px_2().rounded(px(4.0)).bg(theme.chip).text_size(px(12.0)).line_height(px(20.0));
                line.child(label.flex_none().child("Not available"))
            })
    }
}

impl Videos {
    // Those with the most videos first.
    fn channels(&self, table: &Table<Video>) -> Vec<Entry<Self>> {
        let mut counts: HashMap<&SharedString, (&SharedString, usize)> = HashMap::new();
        for line in &table.lines {
            let card = &line.row.card;
            if let (Some(id), Some(name)) = (&card.channel_id, &card.channel) {
                counts.entry(id).or_insert((name, 0)).1 += 1;
            }
        }
        let mut counts: Vec<_> = counts.into_iter().collect();
        counts.sort_unstable_by(|(_, (one, a)), (_, (another, b))| b.cmp(a).then_with(|| one.cmp(another)));
        let chosen = self.channel.as_ref().map(|(id, _)| id);
        let any = Entry::new("Any channel", chosen.is_none(), |this: &mut Self| this.channel = None);
        let channels = counts.into_iter().map(|(id, (name, count))| {
            let channel = (id.clone(), name.clone());
            let choose = move |this: &mut Self| this.channel = Some(channel.clone());
            Entry { detail: Some(grouped(count).into()), ..Entry::new(name.clone(), chosen == Some(id), choose) }
        });
        [any].into_iter().chain(channels).collect()
    }
}

pub fn chip<T: Copy + PartialEq>(
    id: &'static str,
    choices: &'static [(T, &'static str)],
    chosen: T,
    default: T,
) -> Chip {
    let label = choices.iter().find(|(choice, _)| *choice == chosen).map_or("", |(_, name)| name);
    Chip { id, label: label.into(), is_set: chosen != default }
}

pub fn entries<K: 'static, T: Copy + PartialEq + 'static>(
    choices: &'static [(T, &'static str)],
    chosen: T,
    set: fn(&mut K, T),
) -> Vec<Entry<K>> {
    let entry = |(choice, name): &(T, &'static str)| {
        let choice = *choice;
        Entry::new(*name, choice == chosen, move |kind| set(kind, choice))
    };
    choices.iter().map(entry).collect()
}
