use std::borrow::Cow;
use std::rc::Rc;

use ferristube_backend::short;
use ferristube_innertube::{FoundPlaylist, FoundShort, FoundVideo, PlaylistKind, ShortLink, UpNext, is_mix};
use ferristube_text as text;
use ferristube_tidy::{Listed, ListedKind, Part};
use ferristube_ui::icons::Icon;
use ferristube_ui::seconds;
use gpui::{App, ImageSource, SharedString, is_right_to_left};

use crate::not_for_me::Unwanted;
use crate::tools::Tools;

// Between the parts, as YouTube sends them, and as its phone app writes them.
const SENT_DOT: &str = " • ";
const DOT: &str = " · ";

// Everything about a video that a list knows, ready to be drawn.
#[derive(Clone, Default)]
pub struct Video {
    pub id: SharedString,
    pub title: SharedString,
    // What a screen reader says instead, if the title alone isn't enough.
    pub label: Option<SharedString>,
    pub channel: Option<SharedString>,
    pub channel_id: Option<SharedString>,
    // Reads like "@somechannel".
    pub handle: Option<SharedString>,
    // Reads like "1.2M", or "12K watching" while it's live. In another language than English, `age` can have them.
    pub views: Option<SharedString>,
    // What else is known of it, above all its age.
    pub age: Option<SharedString>,
    // The channel, the views and the age.
    pub line: SharedString,
    pub avatar: Option<ImageSource>,
    pub thumbnail: Option<ImageSource>,
    pub badge: Option<SharedString>,
    pub badge_icon: Option<Icon>,
    pub is_live: bool,
    // Private or deleted, and only its place in a playlist is left.
    pub is_unavailable: bool,
    // How much of it was watched, from 0 to 1.
    pub progress: Option<f32>,
    // Set for a Short, which has a player of its own unless it plays as a part of a playlist.
    pub short: Option<Rc<ShortLink>>,
    pub facts: Facts,
    // For `YouTube::watch_page`, to have one of its comments on top.
    pub comment: Option<Rc<str>>,
    // Plays from the downloads, and YouTube isn't asked for it.
    pub is_download: bool,
    // What it plays as a part of.
    pub playlist: Option<Rc<InPlaylist>>,
    // Nothing where YouTube takes no such wishes.
    pub unwanted: Option<Rc<Unwanted>>,
}

// By which it can be hidden, beside what its card says.
#[derive(Clone, Copy, Default)]
pub struct Facts {
    pub kind: ListedKind,
    // In seconds.
    pub length: Option<u32>,
    pub is_for_members: bool,
    pub is_upcoming: bool,
    pub is_music: bool,
    pub is_from_artist: bool,
    pub is_podcast: bool,
    pub has_products: bool,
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

    pub fn listed(&self) -> Listed<'_> {
        let Facts { kind, length, is_for_members, is_upcoming, is_music, is_from_artist, is_podcast, has_products } =
            self.facts;
        Listed {
            title: &self.title,
            channel: self.channel.as_deref(),
            channel_id: self.channel_id.as_deref(),
            progress: self.progress,
            is_live: self.is_live,
            is_for_members,
            is_upcoming,
            length,
            kind,
            is_music,
            is_from_artist,
            is_podcast,
            has_products,
        }
    }

    // The title and the picture to draw, which one of our tools can replace.
    pub fn look(&self, cx: &App) -> (SharedString, Option<ImageSource>) {
        let tools = cx.global::<Tools>();
        let tidy = tools.tidy();
        let branded = tools.branding(&self.id, &self.title, cx);
        // Its ID is the one of its first video, whose better title says nothing about the mix.
        let better = branded.as_ref().filter(|_| !self.is_mix()).and_then(|new| new.title.clone());
        let title = better.unwrap_or_else(|| self.title.clone());
        if tidy.hides(Part::Thumbnails) {
            return (title, None);
        }
        let picture = branded.and_then(|new| new.picture(self.is_live, tidy));
        (title, picture.or_else(|| self.thumbnail.clone()))
    }

    // For a playlist, whose card has the number of its videos where others have their views.
    pub fn other_line(&self) -> SharedString {
        let channel = self.channel.as_deref().unwrap_or_default();
        let rest = self.line.strip_prefix(channel).map_or(&*self.line, |rest| rest.trim_start_matches(DOT));
        SharedString::from(rest.to_owned())
    }

    pub fn short_address(&self) -> String {
        format!("https://youtu.be/{}", self.id)
    }

    // YouTube makes them, and they belong to no channel.
    pub fn is_mix(&self) -> bool {
        self.facts.kind == ListedKind::Mix
    }

    pub fn address(&self) -> String {
        if let Some(mix) = self.playlist.as_ref().filter(|_| self.is_mix()) {
            return format!("https://www.youtube.com/watch?v={}&list={}", self.id, mix.id);
        }
        let page = if self.short.is_some() { "shorts/" } else { "watch?v=" };
        format!("https://www.youtube.com/{page}{}", self.id)
    }
}

// The number of views, and the rest.
fn views_and_age(
    details: Option<&str>,
    views_length: usize,
    has_bare_views: bool,
) -> (Option<SharedString>, Option<SharedString>) {
    let Some(details) = details else { return (None, None) };
    let (views, rest) = details.split_at_checked(views_length).unwrap_or(("", details));
    let known = |text: &str| (!text.is_empty()).then(|| SharedString::from(text.to_owned()));
    let number = views.strip_suffix(" views").or_else(|| views.strip_suffix(" view"));
    let Some(views) = number.or_else(|| (has_bare_views || views.ends_with(" watching")).then_some(views)) else {
        // The word for them says what the triangle would.
        return (None, known(&details.replace(SENT_DOT, DOT)));
    };
    // Some lists have the whole number.
    let digits: String = views.chars().filter(|sign| *sign != ',').collect();
    let views = digits.parse().map_or_else(|_| views.to_owned(), short);
    let rest = rest.trim_start_matches(SENT_DOT).replace(SENT_DOT, DOT);
    (known(&views), known(&rest))
}

fn line(channel: Option<&str>, details: Option<&str>) -> SharedString {
    let details = details.into_iter().flat_map(|details| details.split(SENT_DOT)).map(|part| {
        // Beside a name in other letters, a number would change sides with its word.
        if is_right_to_left(part) { format!("\u{2068}{part}\u{2069}").into() } else { Cow::Borrowed(part) }
    });
    let parts = channel.into_iter().map(Cow::Borrowed).chain(details);
    parts.filter(|part| !part.is_empty()).collect::<Vec<_>>().join(DOT).into()
}

impl From<FoundVideo> for Video {
    fn from(video: FoundVideo) -> Self {
        let (views, age) = views_and_age(video.details.as_deref(), video.views_length, video.has_bare_views);
        Self {
            views,
            age,
            handle: video.handle.map(Into::into),
            facts: Facts {
                kind: if video.short.is_some() { ListedKind::Short } else { ListedKind::Video },
                length: video.length.as_deref().and_then(seconds),
                is_for_members: video.is_for_members,
                is_upcoming: video.is_upcoming,
                is_music: video.is_music,
                is_from_artist: video.is_from_artist,
                is_podcast: false,
                has_products: video.has_products,
            },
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
            is_unavailable: video.is_unavailable,
            progress: video.progress,
            short: video.short.map(Rc::new),
            unwanted: Unwanted::new(video.dismissals),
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
            facts: Facts { kind: ListedKind::Short, ..Facts::default() },
            ..Self::default()
        }
    }
}

// Leads to its first video. Nothing if YouTube doesn't name one.
pub fn first_of(playlist: FoundPlaylist) -> Option<Video> {
    playlist.first_video.is_some().then(|| playlist.into())
}

// The same for Home, where a mix plays on after that.
pub fn mix_or_first_of(playlist: FoundPlaylist) -> Option<Video> {
    let whole = is_mix(&playlist.id).then(|| Rc::new(InPlaylist::new(playlist.id.clone())));
    Some(Video { playlist: whole, ..first_of(playlist)? })
}

// Most of their titles have the word already.
fn mix_label(playlist: &FoundPlaylist) -> Option<SharedString> {
    let word = playlist.count.as_deref().unwrap_or_else(|| text::playlist::MIX.get());
    let is_said = playlist.title.to_lowercase().contains(&word.to_lowercase());
    let label = || text::playlist::mix_label(text::playlist::MixLabelValues { title: &playlist.title, mix: word });
    (is_mix(&playlist.id) && !is_said).then(|| label().into())
}

impl From<FoundPlaylist> for Video {
    fn from(playlist: FoundPlaylist) -> Self {
        Self {
            facts: Facts {
                kind: if is_mix(&playlist.id) { ListedKind::Mix } else { ListedKind::Playlist },
                is_music: playlist.kind == PlaylistKind::Songs,
                is_from_artist: playlist.is_from_artist,
                is_podcast: playlist.kind == PlaylistKind::Podcast,
                ..Facts::default()
            },
            label: mix_label(&playlist),
            unwanted: Unwanted::new(playlist.dismissals),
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
