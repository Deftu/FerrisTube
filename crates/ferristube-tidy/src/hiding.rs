use std::collections::HashSet;

use ferristube_extension::Options;

use crate::words::{Words, fold};
use crate::{
    CHANNELS, INFO, LIVE, LONG_VIDEOS, LONGER_THAN, MEMBERS, MIXES, PLAYLISTS, SHORT_VIDEOS, SHORTER_THAN, UPCOMING,
    WATCHED, WATCHED_FROM, WORDS,
};

// Which videos to leave out of lists.
#[derive(Debug, PartialEq)]
pub struct Hiding {
    channel_ids: HashSet<String>,
    channel_names: HashSet<String>,
    words: Words,
    // From 0 to 1.
    watched_from: Option<f32>,
    is_for_members: bool,
    is_live: bool,
    is_upcoming: bool,
    are_mixes: bool,
    are_playlists: bool,
    // In seconds.
    shorter_than: Option<u32>,
    longer_than: Option<u32>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ListedKind {
    #[default]
    Video,
    // Its length says nothing, as all of them are short.
    Short,
    Mix,
    Playlist,
}

// What a list says about a video.
#[derive(Clone, Copy, Debug, Default)]
pub struct Listed<'a> {
    pub title: &'a str,
    pub channel: Option<&'a str>,
    pub channel_id: Option<&'a str>,
    pub progress: Option<f32>,
    pub is_for_members: bool,
    pub is_live: bool,
    pub is_upcoming: bool,
    // In seconds. Nothing if the list doesn't say.
    pub length: Option<u32>,
    pub kind: ListedKind,
    pub is_music: bool,
    // From an artist's own channel.
    pub is_from_artist: bool,
    pub is_podcast: bool,
    pub has_products: bool,
}

impl Hiding {
    // Nothing if there is nothing to hide.
    pub fn read(options: &Options) -> Option<Self> {
        let is_on = |id| options.is_on(&INFO, id);
        let minutes = |id| (options.number(&INFO, id) * 60.0) as u32;
        let (known, named): (Vec<_>, Vec<_>) = options.list(&INFO, CHANNELS).partition(|entry| entry.name.is_some());
        let hiding = Self {
            channel_ids: known.into_iter().map(|entry| entry.text.clone()).collect(),
            channel_names: named.into_iter().map(|entry| fold(entry.text.trim())).collect(),
            words: Words::new(options.list(&INFO, WORDS).map(|entry| entry.text.as_str())),
            watched_from: is_on(WATCHED).then(|| (options.number(&INFO, WATCHED_FROM) / 100.0) as f32),
            is_for_members: is_on(MEMBERS),
            is_live: is_on(LIVE),
            is_upcoming: is_on(UPCOMING),
            are_mixes: is_on(MIXES),
            are_playlists: is_on(PLAYLISTS),
            shorter_than: is_on(SHORT_VIDEOS).then(|| minutes(SHORTER_THAN)),
            longer_than: is_on(LONG_VIDEOS).then(|| minutes(LONGER_THAN)),
        };
        let is_empty = hiding.channel_ids.is_empty()
            && hiding.channel_names.is_empty()
            && hiding.words.is_empty()
            && hiding.watched_from.is_none()
            && !hiding.is_for_members
            && !hiding.is_live
            && !hiding.is_upcoming
            && !hiding.are_mixes
            && !hiding.are_playlists
            && hiding.shorter_than.is_none()
            && hiding.longer_than.is_none();
        (!is_empty).then_some(hiding)
    }

    pub fn hides(&self, video: &Listed) -> bool {
        (self.is_for_members && video.is_for_members)
            || (self.is_live && video.is_live)
            || (self.is_upcoming && video.is_upcoming)
            || (self.are_mixes && video.kind == ListedKind::Mix)
            || (self.are_playlists && video.kind == ListedKind::Playlist)
            || self.hides_length(video)
            || self.watched_from.is_some_and(|least| video.progress.is_some_and(|progress| progress >= least))
            || video.channel_id.is_some_and(|id| self.channel_ids.contains(id))
            || self.hides_name(video.channel)
            || self.words.are_in(video.title)
    }

    fn hides_length(&self, video: &Listed) -> bool {
        let Some(length) = video.length.filter(|_| video.kind == ListedKind::Video) else { return false };
        self.shorter_than.is_some_and(|most| length < most) || self.longer_than.is_some_and(|least| length > least)
    }

    fn hides_name(&self, channel: Option<&str>) -> bool {
        !self.channel_names.is_empty() && channel.is_some_and(|name| self.channel_names.contains(&fold(name.trim())))
    }
}
