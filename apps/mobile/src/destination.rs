use std::rc::Rc;

use ferristube_innertube::{ExplorePage, FeedKind, PageLink, PostLink, ShortLink, Target, page_link};
use gpui::{App, Context, EventEmitter, SharedString, Window};

use crate::account::Deed;
use crate::drafts::Writing;
use crate::list_page::Listing;
use crate::sheet::{Entry, Menu};
use crate::tabs::Tab;
use crate::video::{InPlaylist, Video};

// Where a link leads.
#[derive(Clone, Debug, PartialEq)]
pub enum Destination {
    Video {
        id: String,
        start: f64,
        playlist: Option<String>,
        // Puts one of its comments on top, and opens them.
        comment: Option<String>,
    },
    Short(ShortLink),
    // Other Shorts with the same sound.
    Sound(Rc<SoundLink>),
    // An ID or a handle.
    Channel {
        id: String,
        tab: Option<String>,
    },
    Playlist(String),
    Post(PostLink),
    Search(String),
    Explore(ExplorePage),
    Tab(Tab),
    // Another website.
    Outside(String),
    // A part of a video that somebody cut out.
    Clip(String),
    // One of the person's own.
    List(Listing),
}

#[derive(Debug, PartialEq)]
pub struct SoundLink {
    pub name: SharedString,
    pub owner: Option<SharedString>,
    // For `YouTube::more_feed`.
    pub token: String,
}

// What a page over the tabs asks for.
#[derive(Clone)]
pub enum PageEvent {
    Open(Rc<Video>),
    // The menu of a video.
    Offer(Rc<Video>),
    // The same, with these at its end.
    OfferWith(Rc<Video>, Vec<Entry>),
    Go(Destination),
    // To the empty search page.
    Search,
    // Asks which playlist to save this video to.
    Save(SharedString),
    Menu(Menu),
    // Opens the field for a comment.
    Write(Box<Writing>),
    // Across the whole screen, with this one first.
    Pictures(Rc<[SharedString]>, usize),
    Say(SharedString),
    Needs(Deed),
    Leave,
}

// For a handler of something that is drawn, which only knows what the page has to ask for.
pub fn emits<T: EventEmitter<PageEvent>, W: 'static>(
    event: PageEvent,
    cx: &Context<T>,
) -> impl Fn(&W, &mut Window, &mut App) + use<T, W> {
    let page = cx.weak_entity();
    move |_, _, cx| {
        let _ = page.update(cx, |_, cx| cx.emit(event.clone()));
    }
}

impl Destination {
    // For the log, which doesn't say more about it.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Video { .. } => "video",
            Self::Short(_) => "Short",
            Self::Sound(_) => "sound",
            Self::Channel { .. } => "channel",
            Self::Playlist(_) => "playlist",
            Self::Post(_) => "post",
            Self::Search(_) => "search",
            Self::Explore(_) => "explore",
            Self::Tab(Tab::Home) => "home",
            Self::Tab(Tab::Shorts) => "Shorts",
            Self::Tab(Tab::Subscriptions) => "subscriptions",
            Self::Tab(Tab::You) => "You",
            Self::Outside(_) => "outside",
            Self::Clip(_) => "clip",
            Self::List(_) => "list",
        }
    }

    pub fn channel(id: impl Into<String>) -> Self {
        let id = id.into();
        match ExplorePage::of_channel(&id) {
            Some(page) => Self::Explore(page),
            None => Self::Channel { id, tab: None },
        }
    }

    pub fn of(target: &Target) -> Self {
        match target {
            Target::Web(address) => Self::at(address).unwrap_or_else(|| Self::Outside(address.clone())),
            Target::Video { video_id, start } => {
                Self::Video { id: video_id.clone(), start: *start, playlist: None, comment: None }
            }
            Target::Short(short) => Self::Short(short.clone()),
            Target::Channel(id) => Self::channel(id),
            Target::Post(link) => Self::Post(link.clone()),
            Target::Search(query) => Self::Search(query.clone()),
        }
    }

    // Nothing for another website.
    pub fn at(address: &str) -> Option<Self> {
        page_link(address).map(Into::into)
    }

    // The video, for a destination that is one.
    pub fn video(self) -> Result<(Rc<Video>, f64), Self> {
        match self {
            Self::Video { id, start, playlist, comment } => {
                let playlist = playlist.map(|id| Rc::new(InPlaylist::new(id)));
                let comment = comment.map(Into::into);
                Ok((Rc::new(Video { playlist, comment, ..Video::with_id(id) }), start))
            }
            other => Err(other),
        }
    }
}

impl From<PageLink> for Destination {
    fn from(link: PageLink) -> Self {
        match link {
            PageLink::Video { id, start, playlist, .. } => Self::Video { id, start, playlist, comment: None },
            PageLink::Short(id) => Self::Short(ShortLink::from_id(id)),
            PageLink::Playlist(id) => Self::Playlist(id),
            PageLink::Channel(id) => Self::channel(id),
            PageLink::ChannelTab { id, params } => Self::Channel { id, tab: Some(params) },
            PageLink::Search(query) => Self::Search(query),
            PageLink::Explore(page) => Self::Explore(page),
            PageLink::Feed(FeedKind::Home) => Self::Tab(Tab::Home),
            PageLink::Feed(FeedKind::Subscriptions) | PageLink::AllSubscriptions => Self::Tab(Tab::Subscriptions),
            PageLink::Feed(FeedKind::History) => Self::List(Listing::History),
            PageLink::Feed(FeedKind::Playlists) => Self::List(Listing::Playlists),
            PageLink::Feed(FeedKind::YourVideos | FeedKind::You) => Self::Tab(Tab::You),
            PageLink::Clip(id) => Self::Clip(id),
            PageLink::Post(link) => Self::Post(link),
        }
    }
}
