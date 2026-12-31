use ferristube_innertube::{Album, Creator, CreatorPage, RichText, SubjectEntry, Subjects, Target};
use gpui::{ImageSource, SharedString};

use crate::images::picture as local_or_web;

// What a video's description has below its text, ready to be drawn. How it looks is up to each app.
pub struct AlbumView {
    pub label: Option<SharedString>,
    pub title: SharedString,
    pub artist: Option<SharedString>,
    pub picture: Option<ImageSource>,
    pub target: Target,
}

// Songs, people or places.
pub struct SubjectsView {
    pub title: SharedString,
    pub subtitle: Option<SharedString>,
    pub note: RichText,
    pub entries: Vec<SubjectView>,
}

pub struct SubjectView {
    pub title: SharedString,
    pub subtitle: Option<SharedString>,
    pub detail: Option<SharedString>,
    pub picture: Option<ImageSource>,
    pub target: Option<Target>,
}

pub struct CreatorView {
    pub name: SharedString,
    pub channel: Option<SharedString>,
    pub subscribers: Option<SharedString>,
    pub avatar: Option<ImageSource>,
    pub videos: Option<CreatorPageView>,
    pub about: Option<CreatorPageView>,
    pub links: Vec<CreatorLinkView>,
}

pub struct CreatorPageView {
    pub label: SharedString,
    pub params: Option<String>,
}

pub struct CreatorLinkView {
    pub title: SharedString,
    pub url: SharedString,
    pub icon: Option<ImageSource>,
}

impl From<Album> for AlbumView {
    fn from(Album { label, title, artist, picture, target }: Album) -> Self {
        Self {
            label: label.map(Into::into),
            title: title.into(),
            artist: artist.map(Into::into),
            picture: picture.map(Into::into),
            target,
        }
    }
}

impl From<Subjects> for SubjectsView {
    fn from(Subjects { title, subtitle, note, entries }: Subjects) -> Self {
        Self {
            title: title.into(),
            subtitle: subtitle.map(Into::into),
            note,
            entries: entries.into_iter().map(Into::into).collect(),
        }
    }
}

impl From<SubjectEntry> for SubjectView {
    fn from(entry: SubjectEntry) -> Self {
        Self {
            title: entry.title.into(),
            subtitle: entry.subtitle.map(Into::into),
            detail: entry.detail.map(Into::into),
            picture: entry.picture.map(local_or_web),
            target: entry.target,
        }
    }
}

impl From<Creator> for CreatorView {
    fn from(creator: Creator) -> Self {
        let page = |CreatorPage { label, params }| CreatorPageView { label: label.into(), params };
        let links = creator.links.into_iter().map(|link| CreatorLinkView {
            title: link.title.into(),
            url: link.url.into(),
            icon: link.icon.map(Into::into),
        });
        Self {
            name: creator.name.into(),
            channel: creator.channel_id.map(Into::into),
            subscribers: creator.subscribers.map(Into::into),
            avatar: creator.avatar.map(Into::into),
            videos: creator.videos.map(page),
            about: creator.about.map(page),
            links: links.collect(),
        }
    }
}
