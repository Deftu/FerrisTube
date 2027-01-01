use gpui::prelude::*;
use gpui::{AnyElement, App, Entity, EntityId, StyleRefinement, Subscription, Window};

use crate::channel::ChannelPage;
use crate::computers::ComputersPage;
use crate::destination::Destination;
use crate::downloads::DownloadsPage;
use crate::list_page::ListPage;
use crate::notifications_page::NotificationsPage;
use crate::playlist_page::PlaylistPage;
use crate::post::PostPage;
use crate::search::SearchPage;
use crate::settings_page::SettingsPage;
use crate::shorts::ShortsPage;
use crate::sound_page::SoundPage;
use crate::tabs::Tab;
use crate::topic_page::TopicPage;

const TABS: usize = 4;
// Someone can go from channel to channel for as long as they like.
const MAX_OPEN: usize = 12;

// What opened over a tab.
#[derive(Clone)]
pub enum Page {
    List(Entity<ListPage>),
    Search(Entity<SearchPage>),
    Channel(Entity<ChannelPage>),
    Playlist(Entity<PlaylistPage>),
    Topic(Entity<TopicPage>),
    Sound(Entity<SoundPage>),
    Shorts(Entity<ShortsPage>),
    Post(Entity<PostPage>),
    Notifications(Entity<NotificationsPage>),
    Computers(Entity<ComputersPage>),
    Downloads(Entity<DownloadsPage>),
    Settings(Entity<SettingsPage>),
}

struct Opened {
    page: Page,
    // Nothing for a page that no link leads to.
    from: Option<Destination>,
    _events: Vec<Subscription>,
}

// Each tab has its own, the newest last.
#[derive(Default)]
pub struct Pages([Vec<Opened>; TABS]);

impl Page {
    // Stays as it was drawn while something else moves.
    pub fn view(&self) -> AnyElement {
        let style = StyleRefinement::default().size_full();
        match self {
            Self::List(page) => page.clone().kept(style).into_any_element(),
            Self::Search(page) => page.clone().kept(style).into_any_element(),
            Self::Channel(page) => page.clone().kept(style).into_any_element(),
            Self::Playlist(page) => page.clone().kept(style).into_any_element(),
            Self::Topic(page) => page.clone().kept(style).into_any_element(),
            Self::Sound(page) => page.clone().kept(style).into_any_element(),
            Self::Shorts(page) => page.clone().kept(style).into_any_element(),
            Self::Post(page) => page.clone().kept(style).into_any_element(),
            Self::Notifications(page) => page.clone().kept(style).into_any_element(),
            Self::Computers(page) => page.clone().kept(style).into_any_element(),
            Self::Downloads(page) => page.clone().kept(style).into_any_element(),
            Self::Settings(page) => page.clone().kept(style).into_any_element(),
        }
    }

    fn id(&self) -> EntityId {
        match self {
            Self::List(page) => page.entity_id(),
            Self::Search(page) => page.entity_id(),
            Self::Channel(page) => page.entity_id(),
            Self::Playlist(page) => page.entity_id(),
            Self::Topic(page) => page.entity_id(),
            Self::Sound(page) => page.entity_id(),
            Self::Shorts(page) => page.entity_id(),
            Self::Post(page) => page.entity_id(),
            Self::Notifications(page) => page.entity_id(),
            Self::Computers(page) => page.entity_id(),
            Self::Downloads(page) => page.entity_id(),
            Self::Settings(page) => page.entity_id(),
        }
    }

    // Whether it goes on behind the bar with the tabs, and leaves room for that at its end.
    pub fn is_behind_bar(&self) -> bool {
        !matches!(self, Self::Shorts(_) | Self::Computers(_) | Self::Post(_))
    }

    // Whether what it shows comes from YouTube.
    fn is_from_youtube(&self) -> bool {
        !matches!(self, Self::Computers(_) | Self::Downloads(_) | Self::Settings(_))
    }

    // One step within the page. Returns whether there was one.
    pub fn go_back(&self, window: &mut Window, cx: &mut App) -> bool {
        match self {
            Self::Search(page) => page.update(cx, |page, cx| page.go_back(window, cx)),
            Self::Channel(page) => page.update(cx, |page, cx| page.go_back(window, cx)),
            Self::Playlist(page) => page.update(cx, PlaylistPage::go_back),
            Self::Computers(page) => page.update(cx, ComputersPage::go_back),
            Self::Settings(page) => page.update(cx, SettingsPage::go_back),
            Self::Shorts(page) => page.update(cx, ShortsPage::go_back),
            Self::Post(page) => page.update(cx, PostPage::go_back),
            Self::List(_) | Self::Topic(_) | Self::Sound(_) | Self::Notifications(_) | Self::Downloads(_) => false,
        }
    }

    // Whether `go_back` would find one.
    pub fn has_step(&self, cx: &App) -> bool {
        match self {
            Self::Search(page) => page.read(cx).has_step(),
            Self::Channel(page) => page.read(cx).has_step(),
            Self::Playlist(page) => page.read(cx).has_step(),
            Self::Computers(page) => page.read(cx).has_step(cx),
            Self::Settings(page) => page.read(cx).has_step(),
            Self::Shorts(page) => page.read(cx).has_panel(),
            Self::Post(page) => page.read(cx).has_step(cx),
            Self::List(_) | Self::Topic(_) | Self::Sound(_) | Self::Notifications(_) | Self::Downloads(_) => false,
        }
    }

    // Follows the back gesture, from 0 to 1.
    pub fn lean(&self, share: f32, cx: &mut App) {
        match self {
            Self::Channel(page) => page.update(cx, |page, cx| page.lean(share, cx)),
            Self::Playlist(page) => page.update(cx, |page, cx| page.lean(share, cx)),
            Self::Shorts(page) => page.update(cx, |page, cx| page.lean(share, cx)),
            Self::List(_)
            | Self::Search(_)
            | Self::Topic(_)
            | Self::Sound(_)
            | Self::Computers(_)
            | Self::Downloads(_)
            | Self::Settings(_)
            | Self::Post(_)
            | Self::Notifications(_) => {}
        }
    }

    // It's out of sight, and nothing on it should go on.
    fn rest(&self, cx: &mut App) {
        if let Self::Channel(page) = self {
            page.update(cx, ChannelPage::rest);
        }
    }
}

impl Pages {
    pub fn top(&self, tab: Tab) -> Option<&Page> {
        self.0[tab as usize].last().map(|opened| &opened.page)
    }

    // What shows once the top one is gone, unless that's the tab's own page.
    pub fn below(&self, tab: Tab) -> Option<&Page> {
        self.0[tab as usize].iter().rev().nth(1).map(|opened| &opened.page)
    }

    pub fn is_at(&self, tab: Tab, place: &Destination) -> bool {
        self.0[tab as usize].last().is_some_and(|opened| opened.from.as_ref() == Some(place))
    }

    pub fn open(
        &mut self,
        tab: Tab,
        page: Page,
        from: Option<Destination>,
        events: impl IntoIterator<Item = Subscription>,
        cx: &mut App,
    ) {
        self.rest(tab, cx);
        let pages = &mut self.0[tab as usize];
        if pages.len() == MAX_OPEN {
            pages.remove(0);
        }
        pages.push(Opened { page, from, _events: events.into_iter().collect() });
    }

    pub fn close(&mut self, tab: Tab) -> Option<Page> {
        self.0[tab as usize].pop().map(|opened| opened.page)
    }

    // Takes a page away that nobody sees, on any tab. Returns whether it was one.
    pub fn drop_covered(&mut self, tab: Tab, id: EntityId) -> bool {
        if self.top(tab).is_some_and(|page| page.id() == id) {
            return false;
        }
        let count = |pages: &[Vec<Opened>]| pages.iter().map(Vec::len).sum::<usize>();
        let before = count(&self.0);
        self.0.iter_mut().for_each(|pages| pages.retain(|opened| opened.page.id() != id));
        count(&self.0) < before
    }

    // What YouTube sent is in another language now.
    pub fn drop_youtube(&mut self) {
        self.0.iter_mut().for_each(|pages| pages.retain(|opened| !opened.page.is_from_youtube()));
    }

    // Returns whether there were any.
    pub fn clear(&mut self, tab: Tab) -> bool {
        let pages = &mut self.0[tab as usize];
        let had_any = !pages.is_empty();
        pages.clear();
        had_any
    }

    pub fn rest(&self, tab: Tab, cx: &mut App) {
        if let Some(page) = self.top(tab) {
            page.rest(cx);
        }
    }
}
