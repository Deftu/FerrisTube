use std::mem;

use ferristube_innertube::ChannelPage;
use ferristube_streamer::Cover;
use ferristube_ui::is_shorts_tab;
use gpui::prelude::*;
use gpui::{
    App, Context, Entity, EventEmitter, Global, Pixels, SharedString, Subscription, Task, TextSpot, Window, div,
};
use log::Level;

use crate::autoscroll::Scroller;
use crate::backend::{Backend, unless_offline};
use crate::card_list::Spot;
use crate::channel_about::{AboutEvent, AboutPanel};
use crate::channel_header::{ChannelHeader, HeaderEvent, PINNED_TABS, channel_margin};
use crate::feed_view::{FeedView, Outside, Placeholder, Reorder, Retry};
use crate::find::{Findable, More, Texts};
use crate::navigation::{PageEvent, Place};
use crate::placeholder::GridOf;
use crate::scrollbar::page_scrollbar;
use crate::shelf::{Filling, HasShelf, Shelf};
use crate::streamer::{Streamer, covers};

const MAX_TABS: usize = 4;

// Set right before a channel opens to show what it says about itself.
pub struct ShowAbout;

impl Global for ShowAbout {}

pub struct ChannelView {
    backend: Backend,
    // The open one is last.
    channels: Shelf<Channel>,
    is_about_open: bool,
    // Opens once the channel is there.
    is_about_wanted: bool,
    _escape: Subscription,
}

struct Channel {
    // As the page was asked for, which can be a handle.
    asked: String,
    id: String,
    // Known once something has loaded.
    name: Option<SharedString>,
    header: Entity<ChannelHeader>,
    // The open one is last.
    tabs: Vec<OpenTab>,
    about: Option<(Entity<AboutPanel>, Subscription)>,
    about_token: Option<String>,
    description: Option<SharedString>,
    _header: Subscription,
}

#[derive(Clone, PartialEq, Eq)]
enum Shown {
    // None for the one the channel opens with.
    Tab(Option<String>),
    Search(String),
}

struct OpenTab {
    shown: Shown,
    feed: Entity<FeedView>,
    is_loaded: bool,
    // Another one than the tab opens with.
    order: Option<String>,
    load: Option<Task<()>>,
    _feed: [Subscription; 3],
}

impl EventEmitter<PageEvent> for ChannelView {}

impl HasShelf for ChannelView {
    fn filling(&self, _: &App) -> Filling {
        self.channels.filling(|_| true)
    }

    fn drop_page(&mut self, used: u64, _: &mut Context<Self>) {
        self.channels.drop_page(used);
    }
}

impl ChannelView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            backend: cx.global::<Backend>().clone(),
            channels: Shelf::default(),
            is_about_open: false,
            is_about_wanted: false,
            _escape: cx.observe_keystrokes(|this, event, _, cx| {
                if event.keystroke.key == "escape"
                    && this.is_about_open
                    && let Some((panel, _)) = this.channels.last().and_then(|channel| channel.about.as_ref())
                {
                    panel.clone().update(cx, AboutPanel::close);
                }
            }),
        }
    }

    // Keeps what is already there if the same one is opened again.
    pub fn open(&mut self, id: String, tab: Option<String>, cx: &mut Context<Self>) {
        self.show(id, Shown::Tab(tab), cx);
    }

    pub fn search(&mut self, id: String, query: String, cx: &mut Context<Self>) {
        self.show(id, Shown::Search(query), cx);
    }

    fn show(&mut self, id: String, shown: Shown, cx: &mut Context<Self>) {
        self.is_about_open = false;
        self.is_about_wanted = cx.has_global::<ShowAbout>();
        if self.is_about_wanted {
            cx.remove_global::<ShowAbout>();
        }
        let has_header = self.is_at(&id);
        let known = self.channels.iter().position(|channel| channel.asked == id || channel.id == id);
        let mut channel = match known {
            Some(index) => self.channels.remove(index),
            None => Channel::new(id, cx),
        };
        let shown = shown.in_channel(channel.header.read(cx));
        channel.header.update(cx, |header, cx| match &shown {
            Shown::Tab(tab) => header.select(tab.clone(), cx),
            Shown::Search(query) => header.select_search(query, cx),
        });

        let is_same_tab = channel.tabs.last().is_some_and(|open| open.shown == shown);
        let known = channel.tabs.iter().position(|open| open.shown == shown);
        let open = known.map_or_else(|| OpenTab::new(shown, &channel.header, cx), |index| channel.tabs.remove(index));
        let is_waiting = !open.is_loaded && open.load.is_none();
        if channel.tabs.len() == MAX_TABS {
            channel.tabs.remove(0);
        }
        // The header stays from tab to tab.
        if has_header && !is_same_tab {
            open.feed.update(cx, |feed, _| feed.enter());
        }
        channel.tabs.push(open);
        self.channels.push(channel);
        self.open_wanted_about(cx);
        if is_waiting {
            self.load(cx);
        }
        cx.notify();
    }

    // For when someone else is signed in, or nobody.
    pub fn forget(&mut self) {
        self.channels.clear();
        self.is_about_open = false;
    }

    pub fn title(&self) -> Option<&str> {
        self.channels.last()?.name.as_deref()
    }

    // Whether it's the person's.
    pub fn is_own(&self, cx: &App) -> bool {
        let me = cx.global::<Streamer>().me();
        self.channels.last().is_some_and(|channel| me.has_channel(&channel.asked) || me.has_channel(&channel.id))
    }

    // Whether this channel is on screen, so that only what is below its header changes.
    pub fn is_at(&self, id: &str) -> bool {
        self.channels.last().is_some_and(|channel| channel.name.is_some() && (channel.asked == id || channel.id == id))
    }

    fn feed(&self) -> Option<&Entity<FeedView>> {
        Some(&self.channels.last()?.tabs.last()?.feed)
    }

    pub fn is_waiting(&self, cx: &App) -> bool {
        self.feed().is_none_or(|feed| feed.read(cx).is_waiting())
    }

    pub fn scroller(&self, cx: &App) -> Option<Scroller> {
        self.feed()?.read(cx).scroller()
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        let Some(channel) = self.channels.last_mut() else { return };
        let Some(open) = channel.tabs.last_mut() else { return };
        let (id, shown) = (channel.id.clone(), open.shown.clone());
        let search = channel.header.read(cx).search_params();
        let (youtube, order) = (self.backend.youtube.clone(), open.order.clone());
        let page = self.backend.run({
            let (id, shown) = (id.clone(), shown.clone());
            async move {
                match shown {
                    Shown::Tab(_) if order.is_some() => youtube.channel(&id, order.as_deref()).await,
                    Shown::Tab(params) => youtube.channel(&id, params.as_deref()).await,
                    Shown::Search(query) => youtube.search_channel(&id, search.as_deref(), &query).await,
                }
            }
        });
        open.load = Some(cx.spawn(async move |this, cx| {
            let page = page.await;
            let _ = this.update(cx, |this, cx| {
                // Another tab's answer can have replaced a handle by now.
                let channel = this.channels.iter_mut().find(|channel| channel.id == id || channel.asked == id);
                let Some(channel) = channel else { return };
                let Some(index) = channel.tabs.iter().position(|open| open.shown == shown) else { return };
                channel.tabs[index].load = None;
                match page {
                    Ok(page) => {
                        channel.set(index, page, cx);
                        this.open_wanted_about(cx);
                    }
                    Err(error) => {
                        log::log!(unless_offline(&error, Level::Error), "the channel didn't load: {error:#}");
                        channel.tabs[index].feed.update(cx, FeedView::fail);
                    }
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn on_header(&mut self, event: &HeaderEvent, cx: &mut Context<Self>) {
        match event {
            HeaderEvent::Page(event) => cx.emit(event.clone()),
            HeaderEvent::Tab(tab) => {
                let Some(channel) = self.channels.last() else { return };
                cx.emit(PageEvent::Go(Place::Channel { id: channel.asked.clone(), tab: tab.clone() }));
            }
            HeaderEvent::Search(query) => {
                let Some(channel) = self.channels.last() else { return };
                cx.emit(PageEvent::Go(Place::ChannelSearch { id: channel.asked.clone(), query: query.clone() }));
            }
            HeaderEvent::About => self.open_about(cx),
        }
    }

    fn open_wanted_about(&mut self, cx: &mut Context<Self>) {
        if self.is_about_wanted && self.channels.last().is_some_and(|channel| channel.name.is_some()) {
            self.is_about_wanted = false;
            self.open_about(cx);
        }
    }

    fn open_about(&mut self, cx: &mut Context<Self>) {
        let Some(channel) = self.channels.last_mut() else { return };
        if channel.about.is_none() {
            let name = channel.name.clone().unwrap_or_default();
            let (description, token) = (channel.description.clone(), channel.about_token.clone());
            let panel = cx.new(|cx| AboutPanel::new(&channel.id, name, description, token, cx));
            let events = cx.subscribe(&panel, |this, _, event, cx| match event {
                AboutEvent::Page(event) => cx.emit(event.clone()),
                AboutEvent::Close => this.close_about(cx),
            });
            channel.about = Some((panel, events));
        }
        self.is_about_open = true;
        cx.notify();
    }

    fn close_about(&mut self, cx: &mut Context<Self>) {
        if mem::take(&mut self.is_about_open) {
            cx.notify();
        }
    }
}

impl Channel {
    fn new(asked: String, cx: &mut Context<ChannelView>) -> Self {
        let header = cx.new(ChannelHeader::new);
        let events = cx.subscribe(&header, |this, _, event, cx| this.on_header(event, cx));
        Self {
            id: asked.clone(),
            asked,
            name: None,
            header,
            tabs: Vec::new(),
            about: None,
            about_token: None,
            description: None,
            _header: events,
        }
    }

    fn set(&mut self, index: usize, mut page: ChannelPage, cx: &mut Context<ChannelView>) {
        let open = &mut self.tabs[index];
        open.is_loaded = true;
        let feed = mem::take(&mut page.feed);
        open.feed.update(cx, |view, cx| match open.order {
            Some(_) => view.refill(feed, cx),
            None => view.set(Some(feed), cx),
        });
        if self.name.is_some() || page.name.is_empty() {
            return;
        }
        self.id.clone_from(&page.id);
        self.name = Some(page.name.clone().into());
        self.description = page.description.clone().map(Into::into);
        self.about_token = page.about.take();
        self.header.update(cx, |header, cx| header.set(page, open.shown == Shown::Tab(None), cx));
        // The first tab can have been asked for by its name.
        let header = self.header.read(cx);
        for open in &mut self.tabs {
            open.shown = open.shown.clone().in_channel(header);
        }
    }
}

impl Shown {
    // The same place, however it was asked for.
    fn in_channel(self, header: &ChannelHeader) -> Self {
        match self {
            Self::Tab(tab) => Self::Tab(header.tab_key(tab)),
            search => search,
        }
    }
}

impl OpenTab {
    fn new(shown: Shown, header: &Entity<ChannelHeader>, cx: &mut Context<ChannelView>) -> Self {
        // Whoever opened that tab or searches for something wants to see them.
        let (is_for_shorts, membership) = match &shown {
            Shown::Tab(Some(tab)) => (is_shorts_tab(tab), header.read(cx).membership_address(tab)),
            Shown::Tab(None) => (false, None),
            Shown::Search(_) => (true, None),
        };
        let header = header.clone().into();
        let feed = cx.new(|cx| {
            let feed = FeedView::new(Some(header), cx).with_margin(channel_margin).with_per_row().with_public_videos();
            let is_shorts_tab = matches!(&shown, Shown::Tab(Some(tab)) if is_shorts_tab(tab));
            let of = if is_shorts_tab { GridOf::Shorts } else { GridOf::PlainVideos };
            let feed = feed.with_placeholder(Placeholder::Grid(of));
            let feed = if is_for_shorts { feed } else { feed.with_hiding(Spot::Channel) };
            match membership {
                Some(url) => feed.with_outside(Outside {
                    title: "Memberships".into(),
                    text: "YouTube's website has more about this channel's memberships.".into(),
                    url,
                }),
                None => feed,
            }
        });
        let events = [
            cx.subscribe(&feed, |_, _, event: &PageEvent, cx| cx.emit(event.clone())),
            cx.subscribe(&feed, |this, feed, _: &Retry, cx| {
                feed.update(cx, |feed, cx| feed.set(None, cx));
                this.load(cx);
            }),
            cx.subscribe(&feed, |this, feed, Reorder(params), cx| {
                let tabs = this.channels.last_mut().map(|channel| &mut channel.tabs);
                if let Some(open) = tabs.and_then(|tabs| tabs.last_mut()).filter(|open| open.feed == feed) {
                    open.order = Some(params.clone());
                    this.load(cx);
                }
            }),
        ];
        Self { shown, feed, is_loaded: false, order: None, load: None, _feed: events }
    }
}

impl Findable for ChannelView {
    fn texts(&mut self, texts: &mut Texts, cx: &mut Context<Self>) {
        if let Some(channel) = self.channels.last() {
            channel.header.read(cx).tell(texts, cx);
        }
        if let Some(feed) = self.feed() {
            feed.update(cx, |feed, cx| feed.texts(texts, cx));
        }
    }

    fn scrollers(&self, _: TextSpot, cx: &Context<Self>) -> Vec<Scroller> {
        self.scroller(cx).into_iter().collect()
    }

    fn show(&mut self, spot: TextSpot, window: &mut Window, cx: &mut Context<Self>) -> Option<Pixels> {
        self.feed()?.update(cx, |feed, cx| feed.show(spot, window, cx))
    }

    fn unfold(&mut self, spot: TextSpot, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(feed) = self.feed() {
            feed.update(cx, |feed, cx| feed.unfold(spot, window, cx));
        }
    }

    fn more(&self, cx: &Context<Self>) -> More {
        self.feed().map_or(More::Nothing, |feed| feed.read(cx).what_follows())
    }

    fn load_next(&mut self, cx: &mut Context<Self>) {
        if let Some(feed) = self.feed() {
            feed.update(cx, Findable::load_next);
        }
    }
}

impl Render for ChannelView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = div().relative().size_full();
        let Some(channel) = self.channels.last() else { return page };
        let Some(open) = channel.tabs.last() else { return page };
        let scroller = open.feed.read(cx).scroller();
        let tabs_top = channel.header.read(cx).tabs_top();
        let is_pinned =
            channel.name.is_some() && scroller.as_ref().is_some_and(|scroller| scrolled_past(scroller, tabs_top));
        channel.header.update(cx, |header, _| header.is_pinned = is_pinned);
        let tabs = is_pinned.then(|| {
            let tabs = channel.header.update(cx, |header, cx| header.render_tabs(PINNED_TABS, window, cx));
            tabs.absolute().top_0().left_0().occlude()
        });
        let is_hidden = covers(Cover::Account, cx) && self.is_own(cx);
        let about = channel.about.as_ref().filter(|_| self.is_about_open && !is_hidden).map(|(panel, _)| panel.clone());
        page.child(open.feed.clone())
            .children(tabs)
            .children(scroller.and_then(|scroller| page_scrollbar(&scroller, cx)))
            .children(about)
    }
}

fn scrolled_past(scroller: &Scroller, position: Pixels) -> bool {
    match scroller {
        Scroller::Page(handle) => -handle.offset().y > position,
        Scroller::List(list) => {
            let top = list.logical_scroll_top();
            top.item_ix > 0 || top.offset_in_item > position
        }
    }
}
