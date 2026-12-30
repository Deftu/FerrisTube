use std::rc::Rc;

use ferristube_innertube::{FoundPlaylist, FoundShort, FoundVideo, PlaylistKind, ShortLink, UpNext};
use ferristube_ui::icons::Icon;
use gpui::{ImageSource, SharedString};

// Between the parts, as YouTube sends them, and as its phone app writes them.
const SENT_DOT: &str = " • ";
const DOT: &str = " · ";

// Everything about a video that a list knows, ready to be drawn.
#[derive(Clone, Default)]
pub struct Video {
    pub id: SharedString,
    pub title: SharedString,
    pub channel: Option<SharedString>,
    pub channel_id: Option<SharedString>,
    // The channel, the views and the age.
    pub line: SharedString,
    pub avatar: Option<ImageSource>,
    pub thumbnail: Option<ImageSource>,
    pub badge: Option<SharedString>,
    pub badge_icon: Option<Icon>,
    pub is_live: bool,
    // How much of it was watched, from 0 to 1.
    pub progress: Option<f32>,
    // Set for a Short, which has a player of its own unless it plays as a part of a playlist.
    pub short: Option<Rc<ShortLink>>,
    // For `YouTube::watch_page`, to have one of its comments on top.
    pub comment: Option<Rc<str>>,
    // What it plays as a part of.
    pub playlist: Option<Rc<InPlaylist>>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InPlaylist {
    pub id: String,
    pub is_shuffled: bool,
    // Keeps a shuffled one in the same order.
    pub params: Option<String>,
}

impl InPlaylist {
    pub fn new(id: String) -> Self {
        Self { id, ..Self::default() }
    }
}

impl Video {
    pub fn with_id(id: String) -> Self {
        Self { id: id.into(), ..Self::default() }
    }

    pub fn address(&self) -> String {
        let page = if self.short.is_some() { "shorts/" } else { "watch?v=" };
        format!("https://www.youtube.com/{page}{}", self.id)
    }
}

fn line(channel: Option<&str>, details: Option<&str>) -> SharedString {
    let parts = channel.into_iter().chain(details.into_iter().flat_map(|details| details.split(SENT_DOT)));
    parts.filter(|part| !part.is_empty()).collect::<Vec<_>>().join(DOT).into()
}

impl From<FoundVideo> for Video {
    fn from(video: FoundVideo) -> Self {
        Self {
            line: line(video.channel.as_deref(), video.details.as_deref()),
            id: video.video_id.into(),
            title: video.title.into(),
            channel: video.channel.map(Into::into),
            channel_id: video.channel_id.map(Into::into),
            avatar: video.channel_avatar.map(Into::into),
            thumbnail: video.thumbnail.map(Into::into),
            badge: video.length.map(Into::into),
            badge_icon: video.is_song.then_some(Icon::Music),
            is_live: video.is_live,
            progress: video.progress,
            short: video.short.map(Rc::new),
            ..Self::default()
        }
    }
}

impl From<UpNext> for Video {
    fn from(video: UpNext) -> Self {
        Self {
            line: line(video.channel.as_deref(), video.details.as_deref()),
            id: video.video_id.into(),
            title: video.title.into(),
            channel: video.channel.map(Into::into),
            thumbnail: video.thumbnail.map(Into::into),
            ..Self::default()
        }
    }
}

impl From<FoundShort> for Video {
    fn from(mut short: FoundShort) -> Self {
        // The one on the card is loaded already, so the Short opens with it.
        if short.thumbnail.is_some() {
            short.link.thumbnail.clone_from(&short.thumbnail);
        }
        Self {
            id: short.video_id.into(),
            title: short.title.into(),
            line: short.details.unwrap_or_default().into(),
            thumbnail: short.thumbnail.map(Into::into),
            badge: short.badge.map(Into::into),
            short: Some(Rc::new(short.link)),
            ..Self::default()
        }
    }
}

// Leads to its first video. Nothing if YouTube doesn't name one.
pub fn first_of(playlist: FoundPlaylist) -> Option<Video> {
    playlist.first_video.is_some().then(|| playlist.into())
}

impl From<FoundPlaylist> for Video {
    fn from(playlist: FoundPlaylist) -> Self {
        Self {
            id: playlist.first_video.unwrap_or_default().into(),
            title: playlist.title.into(),
            line: line(playlist.channel.as_deref(), playlist.details.as_deref()),
            channel: playlist.channel.map(Into::into),
            channel_id: playlist.channel_id.map(Into::into),
            thumbnail: playlist.thumbnail.map(Into::into),
            badge: playlist.count.map(Into::into),
            badge_icon: Some(match playlist.kind {
                PlaylistKind::Videos => Icon::Playlist,
                PlaylistKind::Songs => Icon::Music,
                PlaylistKind::Podcast => Icon::Podcasts,
            }),
            ..Self::default()
        }
    }
}
