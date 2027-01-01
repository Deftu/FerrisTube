use ferristube_backend::{Word, word};
use ferristube_innertube::FeedKind;
use gpui::{App, SharedString};
use serde::{Deserialize, Serialize};

use crate::navigation::Place;

const WATCH_LATER: &str = "WL";

// What the app opens with, unless a link from outside comes first.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "String", into = "String")]
pub enum StartPage {
    #[default]
    Home,
    Shorts,
    Subscriptions,
    WatchLater,
    History,
    Playlists,
    Downloads,
}

impl StartPage {
    pub const ALL: [Self; 7] = [
        Self::Home,
        Self::Shorts,
        Self::Subscriptions,
        Self::WatchLater,
        Self::History,
        Self::Playlists,
        Self::Downloads,
    ];

    pub fn label(self, cx: &App) -> SharedString {
        match self {
            Self::Home => word(Word::Home, cx),
            Self::Shorts => word(Word::Shorts, cx),
            Self::Subscriptions => word(Word::Subscriptions, cx),
            Self::WatchLater => word(Word::WatchLater, cx),
            Self::History => word(Word::History, cx),
            Self::Playlists => word(Word::Playlists, cx),
            Self::Downloads => "Downloads".into(),
        }
    }

    fn id(self) -> &'static str {
        match self {
            Self::Home => "home",
            Self::Shorts => "shorts",
            Self::Subscriptions => "subscriptions",
            Self::WatchLater => "watch-later",
            Self::History => "history",
            Self::Playlists => "playlists",
            Self::Downloads => "downloads",
        }
    }

    // Home stands in for a page that needs an account.
    pub fn place(self, is_signed_in: bool) -> Place {
        match self {
            Self::Shorts => Place::Short(None),
            Self::Downloads => Place::Downloads,
            Self::Subscriptions if is_signed_in => Place::Feed(FeedKind::Subscriptions),
            Self::WatchLater if is_signed_in => Place::Playlist(WATCH_LATER.to_owned()),
            Self::History if is_signed_in => Place::Feed(FeedKind::History),
            Self::Playlists if is_signed_in => Place::Feed(FeedKind::Playlists),
            _ => Place::HOME,
        }
    }
}

impl From<String> for StartPage {
    fn from(id: String) -> Self {
        Self::ALL.into_iter().find(|page| page.id() == id).unwrap_or_default()
    }
}

impl From<StartPage> for String {
    fn from(page: StartPage) -> Self {
        page.id().to_owned()
    }
}
