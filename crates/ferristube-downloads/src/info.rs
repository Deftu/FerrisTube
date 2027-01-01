use std::ops::Deref;
use std::sync::Arc;

use ferristube_innertube::{MostReplayed, ReplayPeak, ReplayPoint, Storyboard, StoryboardLevel};
use jiff::Timestamp;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::linked_text::{LinkedText, is_web};
use crate::picture::Picture;

const MAX_CHANNELS: usize = 50;
const MAX_CHAPTERS: usize = 500;
const MAX_KEYWORDS: usize = 500;
const MAX_POINTS: usize = 1000;
const MAX_PEAKS: usize = 20;
const MAX_END_CARDS: usize = 20;
const MAX_SEGMENTS: usize = 500;
const MAX_LISTS: usize = 20;
const MAX_ENTRIES: usize = 100;

// What YouTube knew about a video when it was asked. Anything can be missing.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Info {
    // When it was asked. The counts are from then.
    pub asked: Option<Timestamp>,
    pub description: LinkedText,
    pub hashtags: LinkedText,
    // Reads like "Mar 5, 2007", in the language of the app.
    pub date: Option<String>,
    pub published: Option<Date>,
    // Reads like "2.8B views".
    pub views: Option<String>,
    // Reads like "2,862,645,959 views".
    pub exact_views: Option<String>,
    pub view_count: Option<u64>,
    // Reads like "14M".
    pub likes: Option<String>,
    pub like_count: Option<u64>,
    // An estimate by Return YouTube Dislike.
    pub dislikes: Option<u64>,
    // The one it's on first, then the ones that made it with them.
    pub channels: Vec<Creator>,
    // Reads like "Some Channel and 3 more", if there are several.
    pub credit: Option<String>,
    // In the language that YouTube had for the person then.
    pub category: Option<String>,
    pub(crate) is_music: bool,
    pub keywords: Vec<String>,
    pub chapters: Vec<Chapter>,
    pub broadcast: Option<Broadcast>,
    pub is_age_limited: Option<bool>,
    // The code of the one that is spoken in it.
    pub language: Option<String>,
    pub replays: Option<Replays>,
    pub previews: Option<Previews>,
    pub end_cards: Vec<EndCard>,
    // The music, games, people or places in it.
    pub subjects: Vec<SubjectList>,
    pub playlist: Option<PlaylistInfo>,
    // Marked by viewers, for SponsorBlock.
    pub segments: Vec<SavedSegment>,
    // By viewers, for DeArrow.
    pub better_title: Option<String>,
    // The name of the file with them.
    pub(crate) comments: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Creator {
    pub id: String,
    pub name: String,
    // Reads like "@name".
    pub handle: Option<String>,
    // Reads like "1.8K subscribers".
    pub subscribers: Option<String>,
    pub is_verified: bool,
    pub picture: Option<Picture>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Chapter {
    pub title: String,
    pub start: f64,
    #[serde(default)]
    pub picture: Option<Picture>,
}

// For what was a stream or a premiere.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Broadcast {
    pub is_premiere: bool,
    pub started: Option<Timestamp>,
    pub ended: Option<Timestamp>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Replays {
    // Start, length and how often, from 0 to 1.
    points: Vec<[f64; 3]>,
    peaks: Vec<Peak>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Peak {
    time: f64,
    start: f64,
    end: f64,
    label: String,
}

// Small pictures of the whole video, many to a sheet.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Previews {
    width: u32,
    height: u32,
    tiles: u32,
    columns: u32,
    rows: u32,
    interval: f64,
    pub(crate) sheets: Vec<Picture>,
}

// What the channel put over the last seconds.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EndCard {
    pub title: String,
    pub details: Option<String>,
    pub start: f64,
    pub end: f64,
    pub url: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SubjectList {
    // Reads like "Music".
    pub title: String,
    pub subtitle: Option<String>,
    pub entries: Vec<Subject>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Subject {
    pub title: String,
    pub subtitle: Option<String>,
    // Of a song, its album.
    pub detail: Option<String>,
    pub url: Option<String>,
    pub picture: Option<Picture>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlaylistInfo {
    pub id: String,
    pub title: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedSegment {
    pub id: String,
    pub name: String,
    pub start: f64,
    pub end: f64,
}

// One info for the manifest, the list and the page. Two are the same if nobody has changed either.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SharedInfo(Arc<Info>);

impl From<Info> for SharedInfo {
    fn from(info: Info) -> Self {
        Self(Arc::new(info))
    }
}

impl Deref for SharedInfo {
    type Target = Info;

    fn deref(&self) -> &Info {
        &self.0
    }
}

impl PartialEq for SharedInfo {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl SharedInfo {
    pub(crate) fn edit(&mut self) -> &mut Info {
        Arc::make_mut(&mut self.0)
    }
}

fn is_time(time: f64) -> bool {
    time.is_finite() && time >= 0.0
}

impl Info {
    // A song or a music video. Not every download knows it of itself.
    pub fn is_music(&self) -> bool {
        self.is_music || self.category.as_deref() == Some("Music")
    }

    // What a file says can be anything. What makes no sense is left out.
    pub(crate) fn check(&mut self) {
        self.description.check();
        self.hashtags.check();
        self.channels.truncate(MAX_CHANNELS);
        self.keywords.truncate(MAX_KEYWORDS);
        self.chapters.retain(|chapter| is_time(chapter.start));
        self.chapters.truncate(MAX_CHAPTERS);
        self.end_cards.retain(|card| is_time(card.start) && is_time(card.end));
        self.end_cards.truncate(MAX_END_CARDS);
        self.segments.retain(|segment| is_time(segment.start) && is_time(segment.end) && segment.start < segment.end);
        self.segments.truncate(MAX_SEGMENTS);
        self.subjects.truncate(MAX_LISTS);
        for list in &mut self.subjects {
            list.entries.truncate(MAX_ENTRIES);
        }
        let entries = self.subjects.iter_mut().flat_map(|list| &mut list.entries).map(|entry| &mut entry.url);
        for url in entries.chain(self.end_cards.iter_mut().map(|card| &mut card.url)) {
            url.take_if(|url| !is_web(url));
        }
        if let Some(replays) = &mut self.replays {
            replays.check();
        }
        self.replays.take_if(|replays| replays.points.is_empty());
        self.previews.take_if(|previews| !previews.is_sound());
    }

    // What YouTube no longer tells stays as it was.
    pub(crate) fn keep_from(&mut self, old: Self) {
        fn keep<T>(new: &mut Option<T>, old: Option<T>) {
            if new.is_none() {
                *new = old;
            }
        }
        fn keep_all<T>(new: &mut Vec<T>, old: Vec<T>) {
            if new.is_empty() {
                *new = old;
            }
        }
        self.keep_files(&old);
        if self.description.is_empty() {
            self.description = old.description;
        }
        if self.hashtags.is_empty() {
            self.hashtags = old.hashtags;
        }
        if self.views.is_none() && self.view_count.is_none() {
            (self.views, self.exact_views, self.view_count) = (old.views, old.exact_views, old.view_count);
        }
        if self.likes.is_none() && self.like_count.is_none() {
            (self.likes, self.like_count) = (old.likes, old.like_count);
        }
        if self.channels.is_empty() {
            (self.channels, self.credit) = (old.channels, old.credit);
        }
        keep(&mut self.date, old.date);
        keep(&mut self.published, old.published);
        keep(&mut self.dislikes, old.dislikes);
        keep(&mut self.category, old.category);
        self.is_music |= old.is_music;
        keep(&mut self.broadcast, old.broadcast);
        keep(&mut self.is_age_limited, old.is_age_limited);
        keep(&mut self.language, old.language);
        keep(&mut self.replays, old.replays);
        keep(&mut self.previews, old.previews);
        keep(&mut self.playlist, old.playlist);
        keep(&mut self.better_title, old.better_title);
        keep(&mut self.comments, old.comments);
        keep_all(&mut self.keywords, old.keywords);
        keep_all(&mut self.chapters, old.chapters);
        keep_all(&mut self.end_cards, old.end_cards);
        keep_all(&mut self.subjects, old.subjects);
        keep_all(&mut self.segments, old.segments);
    }

    // The same picture isn't loaded twice. One that moved is: another one gets its file.
    fn keep_files(&mut self, old: &Self) {
        let known: Vec<_> = old.pictures().filter(|picture| picture.file.is_some()).collect();
        for (place, picture) in self.places() {
            let same = known.iter().find(|known| known.address == picture.address && known.is_at(&place));
            if let Some(same) = same {
                picture.file.clone_from(&same.file);
            }
        }
    }

    pub(crate) fn pictures(&self) -> impl Iterator<Item = &Picture> {
        let channels = self.channels.iter().filter_map(|channel| channel.picture.as_ref());
        let chapters = self.chapters.iter().filter_map(|chapter| chapter.picture.as_ref());
        let entries = self.subjects.iter().flat_map(|list| &list.entries).filter_map(|entry| entry.picture.as_ref());
        let sheets = self.previews.iter().flat_map(|previews| &previews.sheets);
        channels.chain(chapters).chain(entries).chain(sheets)
    }

    // With the name of each one's file, which only lacks its extension.
    pub(crate) fn places(&mut self) -> impl Iterator<Item = (String, &mut Picture)> {
        fn named<'a>(
            name: &'static str,
            pictures: impl Iterator<Item = Option<&'a mut Picture>>,
        ) -> impl Iterator<Item = (String, &'a mut Picture)> {
            let pictures = pictures.enumerate();
            pictures.filter_map(move |(index, picture)| Some((format!("{name}-{index}"), picture?)))
        }
        let channels = self.channels.iter_mut().map(|channel| channel.picture.as_mut());
        let chapters = self.chapters.iter_mut().map(|chapter| chapter.picture.as_mut());
        let entries = self.subjects.iter_mut().flat_map(|list| &mut list.entries).map(|entry| entry.picture.as_mut());
        let sheets = self.previews.iter_mut().flat_map(|previews| &mut previews.sheets).map(Some);
        named(CHANNEL, channels)
            .chain(named(CHAPTER, chapters))
            .chain(named(SUBJECT, entries))
            .chain(named(SHEET, sheets))
    }

    pub(crate) fn forget_files(&mut self) {
        self.places().for_each(|(_, picture)| picture.file = None);
        self.comments = None;
    }

    pub(crate) fn files(&self) -> impl Iterator<Item = &str> {
        self.pictures().filter_map(|picture| picture.file.as_deref()).chain(self.comments.as_deref())
    }
}

pub const CHANNEL: &str = "channel";
pub const CHAPTER: &str = "chapter";
pub const SUBJECT: &str = "subject";
pub const SHEET: &str = "previews";

impl Replays {
    fn check(&mut self) {
        self.points.retain(|point| point.iter().all(|number| is_time(*number)));
        self.points.truncate(MAX_POINTS);
        self.points.sort_by(|a, b| a[0].total_cmp(&b[0]));
        self.peaks.retain(|peak| [peak.time, peak.start, peak.end].into_iter().all(is_time));
        self.peaks.truncate(MAX_PEAKS);
    }
}

impl From<MostReplayed> for Replays {
    fn from(replayed: MostReplayed) -> Self {
        let point = |point: ReplayPoint| [point.start, point.length, f64::from(point.intensity)];
        let peak = |peak: ReplayPeak| Peak { time: peak.time, start: peak.start, end: peak.end, label: peak.label };
        Self {
            points: replayed.points.into_iter().map(point).collect(),
            peaks: replayed.peaks.into_iter().map(peak).collect(),
        }
    }
}

impl From<&Replays> for MostReplayed {
    fn from(saved: &Replays) -> Self {
        let point = |&[start, length, intensity]: &[f64; 3]| ReplayPoint {
            start,
            length,
            intensity: intensity.clamp(0.0, 1.0) as f32,
        };
        let peak =
            |peak: &Peak| ReplayPeak { time: peak.time, start: peak.start, end: peak.end, label: peak.label.clone() };
        Self { points: saved.points.iter().map(point).collect(), peaks: saved.peaks.iter().map(peak).collect() }
    }
}

impl From<&StoryboardLevel> for Previews {
    fn from(level: &StoryboardLevel) -> Self {
        Self {
            width: level.width,
            height: level.height,
            tiles: level.tiles,
            columns: level.columns,
            rows: level.rows,
            interval: level.interval,
            sheets: level.sheets.iter().map(|sheet| Picture::at(sheet.as_ref())).collect(),
        }
    }
}

impl Previews {
    // `sheets` are the places of its files.
    pub(crate) fn level(&self, sheets: Vec<Arc<str>>) -> StoryboardLevel {
        StoryboardLevel {
            width: self.width,
            height: self.height,
            tiles: self.tiles,
            columns: self.columns,
            rows: self.rows,
            interval: self.interval,
            sheets,
        }
    }

    fn is_sound(&self) -> bool {
        let sheets = self.sheets.iter().map(|sheet| sheet.address.as_str().into()).collect();
        Storyboard::saved(self.level(sheets)).is_some()
    }
}
