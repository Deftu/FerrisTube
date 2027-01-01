use std::rc::Rc;

use ferristube_innertube::{ExplorePage, FeedKind, PageLink, PostLink, ShortLink, Target, page_link};
use gpui::{App, SharedString};

use crate::cleanup_page::ListName;
use crate::collaborators::Collaborators;
use crate::context_menu::{Action, ContextMenu};
use crate::downloads::ListOrder;
use crate::extensions::Extensions;

#[derive(Clone, Debug, PartialEq)]
pub enum Place {
    Feed(FeedKind),
    // `comment` is the one that the link leads to.
    Video { video_id: String, start: f64, playlist: Option<String>, comment: Option<String> },
    // Turns into the video it's from.
    Clip(String),
    // Without a link, YouTube picks the first one.
    Short(Option<ShortLink>),
    Search(String),
    Channel { id: String, tab: Option<String> },
    // What a search among one channel's videos finds.
    ChannelSearch { id: String, query: String },
    Post(PostLink),
    Playlist(String),
    Explore(ExplorePage),
    Cleanup(ListName),
    Settings,
    Downloads,
    // The ID of a video that plays from the downloads.
    Saved(String),
}

impl Place {
    pub const HOME: Self = Self::Feed(FeedKind::Home);

    // For the log, which doesn't say more about it.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Feed(_) => "feed",
            Self::Video { .. } => "video",
            Self::Clip(_) => "clip",
            Self::Short(_) => "Shorts",
            Self::Search(_) => "search",
            Self::Channel { .. } | Self::ChannelSearch { .. } => "channel",
            Self::Post(_) => "post",
            Self::Playlist(_) => "playlist",
            Self::Explore(_) => "explore",
            Self::Cleanup(_) => "cleanup",
            Self::Settings => "settings",
            Self::Downloads => "downloads",
            Self::Saved(_) => "downloaded video",
        }
    }

    pub fn video(video_id: impl Into<String>) -> Self {
        Self::Video { video_id: video_id.into(), start: 0.0, playlist: None, comment: None }
    }

    pub fn channel(id: impl Into<String>) -> Self {
        let id = id.into();
        match ExplorePage::of_channel(&id) {
            Some(page) => Self::Explore(page),
            None => Self::Channel { id, tab: None },
        }
    }

    // A Short can open on the page for normal videos instead.
    pub fn preferred(self, cx: &App) -> Self {
        match self {
            Self::Short(Some(link)) if cx.global::<Extensions>().tidy().opens_shorts_as_videos => {
                Self::video(link.video_id)
            }
            place => place,
        }
    }

    // Whether going from one to the other leaves the frame of the page in place: the player, or a list of Shorts.
    pub fn is_like(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Short(_), Self::Short(_)) => true,
            _ => self == other || (self.has_player() && other.has_player()),
        }
    }

    // Whether the player is on it.
    pub fn has_player(&self) -> bool {
        matches!(self, Self::Video { .. } | Self::Saved(_))
    }

    // Nothing for a page that the app can't show.
    pub fn at(url: &str) -> Option<Self> {
        page_link(url).map(Into::into)
    }

    // Nothing for another website.
    pub fn of(target: &Target) -> Option<Self> {
        Some(match target {
            Target::Web(url) => return Self::at(url),
            Target::Video { video_id, start } => {
                Self::Video { video_id: video_id.clone(), start: *start, playlist: None, comment: None }
            }
            Target::Short(link) => Self::Short(Some(link.clone())),
            Target::Channel(id) => Self::channel(id),
            Target::Post(link) => Self::Post(link.clone()),
            Target::Search(query) => Self::Search(query.clone()),
        })
    }
}

impl From<PageLink> for Place {
    fn from(link: PageLink) -> Self {
        match link {
            PageLink::Video { id, start, playlist, comment } => Self::Video { video_id: id, start, playlist, comment },
            PageLink::Clip(id) => Self::Clip(id),
            PageLink::Short(id) => Self::Short(Some(ShortLink::from_id(id))),
            PageLink::Playlist(id) => Self::Playlist(id),
            PageLink::Channel(id) => Self::channel(id),
            PageLink::Post(link) => Self::Post(link),
            PageLink::Search(query) => Self::Search(query),
            PageLink::Feed(kind) => Self::Feed(kind),
            PageLink::Explore(page) => Self::Explore(page),
            PageLink::ChannelTab { id, params } => Self::Channel { id, tab: Some(params) },
            PageLink::AllSubscriptions => Self::Cleanup(ListName::Subscriptions),
        }
    }
}

#[derive(Clone)]
pub enum PageEvent {
    Go(Place),
    Notice(SharedString),
    Menu(ContextMenu),
    Act(Action),
    SignIn,
    Download(ListOrder),
    // Who made a video together.
    Collaborators(Rc<Collaborators>),
}
