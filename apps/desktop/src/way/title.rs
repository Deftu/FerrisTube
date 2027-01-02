use ferristube_backend::{Word, word};
use ferristube_innertube::FeedKind;
use ferristube_streamer::Cover;
use ferristube_text as text;
use gpui::{App, SharedString};

use super::Visit;
use crate::icons::Icon;
use crate::navigation::Place;
use crate::streamer::{covers, without_handles};

// What a page was called when it was left.
#[derive(Clone, Default)]
pub struct PageTitle {
    // Nothing if it hadn't loaded, or has no name of its own.
    pub text: Option<SharedString>,
    // Whether it says something about the person, which Streamer mode covers.
    pub is_personal: bool,
}

impl PageTitle {
    pub(super) fn forget(&mut self) {
        if self.is_personal {
            self.text = None;
        }
    }
}

impl Visit {
    pub(super) fn label(&self, cx: &App) -> SharedString {
        let is_covered = self.title.is_personal && (covers(Cover::Titles, cx) || covers(Cover::Pages, cx));
        match self.title.text.as_ref().filter(|text| !is_covered && !text.is_empty()) {
            Some(text) => without_handles(text, cx),
            None => kind(&self.place, cx),
        }
    }

    pub(super) fn icon(&self) -> Icon {
        match &self.place {
            Place::Feed(FeedKind::Home) => Icon::Home,
            Place::Feed(FeedKind::Subscriptions) | Place::Cleanup(_) => Icon::Subscriptions,
            Place::Feed(FeedKind::History) => Icon::History,
            Place::Feed(FeedKind::Playlists) | Place::Playlist(_) => Icon::Playlist,
            Place::Feed(FeedKind::YourVideos) => Icon::YourVideos,
            Place::Feed(FeedKind::You) | Place::Channel { .. } | Place::ChannelSearch { .. } => Icon::Account,
            Place::Video { .. } | Place::Clip(_) => Icon::PlayOutline,
            Place::Short(_) => Icon::Shorts,
            Place::Search(_) => Icon::Search,
            Place::Post(_) => Icon::Forum,
            Place::Explore(_) => Icon::Trending,
            Place::Settings => Icon::SettingsOutline,
            Place::Downloads => Icon::Download,
            Place::Saved(_) => Icon::DownloadDone,
        }
    }
}

fn kind(place: &Place, cx: &App) -> SharedString {
    match place {
        Place::Feed(FeedKind::Home) => word(Word::Home, cx),
        Place::Feed(FeedKind::Subscriptions) => word(Word::Subscriptions, cx),
        Place::Feed(FeedKind::History) => word(Word::History, cx),
        Place::Feed(FeedKind::Playlists) => word(Word::Playlists, cx),
        Place::Feed(FeedKind::YourVideos) => text::way::YOUR_VIDEOS.get().into(),
        Place::Feed(FeedKind::You) => word(Word::You, cx),
        Place::Video { .. } | Place::Clip(_) => text::way::VIDEO.get().into(),
        Place::Short(_) => word(Word::Shorts, cx),
        Place::Search(_) => word(Word::Search, cx),
        Place::Channel { .. } | Place::ChannelSearch { .. } => text::way::CHANNEL.get().into(),
        Place::Post(_) => text::way::POST.get().into(),
        Place::Playlist(_) => text::way::PLAYLIST.get().into(),
        Place::Explore(_) => text::way::EXPLORE.get().into(),
        Place::Cleanup(list) => list.name(cx),
        Place::Settings => word(Word::Settings, cx),
        Place::Downloads => text::way::DOWNLOADS.get().into(),
        Place::Saved(_) => text::way::DOWNLOADED_VIDEO.get().into(),
    }
}
