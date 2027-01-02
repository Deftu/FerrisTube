use std::collections::HashMap;
use std::mem::replace;
use std::ops::Range;
use std::rc::Rc;
use std::time::Duration;

use anyhow::Result;
use ferristube_backend::{Backend, Clicks, KnownWords, Word, unless_offline, word, word_or};
use ferristube_innertube::{
    Card, ExplorePage, Feed as FoundFeed, FeedKind, LikeStatus, PageLink, Section, YouTube, page_link,
};
use ferristube_phone_sys::{Haptic, haptic};
use ferristube_text as text;
use ferristube_tidy::{Part, Sieve, Sifted, Spot};
use ferristube_ui::icons::Icon;
use ferristube_ui::theme::Theme;
use gpui::prelude::*;
use gpui::{
    AnyElement, App, ClickEvent, Context, DispatchPhase, Div, Edges, Entity, EventEmitter, FontWeight, HitboxBehavior,
    ListAlignment, ListOffset, ListScrollEvent, ListState, Pixels, Rgba, Role, ScrollEvent, ScrollHandle, ScrollSource,
    SharedString, Subscription, Task, TouchPhase, Window, canvas, div, list, px,
};
use log::Level;

use crate::account::Deed as NeedsAccount;
use crate::bell::Unseen;
use crate::channel_strip::{Followed, channel_strip};
use crate::destination::PageEvent;
use crate::downloads::DownloadList;
use crate::feed_tabs::{FeedTab, feed_tabs, feed_tabs_height};
use crate::home_card::{Deed, ground, home_card, waiting_card};
use crate::letters::Grows;
use crate::motion::{CLIMB, HEADER, Spring};
use crate::not_for_me::{OnChange, entries as wishes, gone_card};
use crate::over::Over;
use crate::post::PostCard;
use crate::press::Touchable;
use crate::rating::rate;
use crate::refresh::Refresh;
use crate::sheet::{Entry, Menu as SheetMenu};
use crate::shorts_shelf::Shelf;
use crate::soon::{message, wide_button};
use crate::stand::Stand;
use crate::tabs::{SUBSCRIPTIONS_IN_BAR, TABS, bar_height};
use crate::tools::{Tools, hides};
use crate::top_bar::{TOP_BAR, top_bar};
use crate::video::{Video, mix_or_first_of};
use crate::video_row::{video_row, waiting_row};
use crate::wide::{Grid, in_the_middle, is_large, page_insets, page_width};

// Drawn past the edges of the screen, so that a thrown list has its pictures in time.
const OVERDRAW: f32 = 800.0;
// This many lines before the end, more is asked for.
const EARLY: usize = 5;
// So many pages in a row may have nothing to show before it stops asking.
const MAX_EMPTY_PAGES: usize = 3;
// The small player mustn't cover the last video for good.
const LAST_SPACE: f32 = 140.0;
// From this line on, it glides to the top.
const CLIMBS: usize = 4;

// Beside the person's own feeds. The last ones are behind "More".
const TOPICS: [(Word, &str); 4] = [
    (Word::Music, "https://www.youtube.com/music"),
    (Word::Live, "https://www.youtube.com/live"),
    (Word::Gaming, "https://www.youtube.com/gaming"),
    (Word::Podcasts, "https://www.youtube.com/podcasts"),
];
const TOPICS_SHOWN: usize = 2;

// One of the names on top.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Feed {
    Home,
    Subscriptions,
    Topic(usize),
}

pub enum HomeEvent {
    // What a post asks for.
    Page(PageEvent),
    Bell,
    Open(Rc<Video>),
    Menu(Rc<Video>),
    Search,
    // Another name on top was pressed.
    Turn(Feed),
    Offer(SheetMenu),
    // The video, with its comments open.
    Comments(Rc<Video>),
    Save(Rc<Video>),
    Needs(NeedsAccount),
    Say(SharedString),
    Channel(SharedString),
    // The start of the list is there.
    Loaded,
    SignIn,
    // YouTube can't be reached, but the downloads can.
    Downloads,
}

// Home, or the newest videos of the subscriptions, which look the same.
pub struct Home {
    backend: Backend,
    kind: FeedKind,
    state: State,
    // What shows in it, for Home. The subscriptions have a list of their own.
    feed: Feed,
    tabs: Vec<FeedTab>,
    tab_scroll: ScrollHandle,
    // Of the subscriptions.
    channels: Vec<Followed>,
    channel_scroll: ScrollHandle,
    _channels: Option<Task<()>>,
    // What the person liked here, and when. It ends with the list.
    liked: HashMap<SharedString, Liked>,
    sieve: Sieve,
    items: Sifted<Item>,
    // Which of the items each line of the list shows.
    lines: Vec<Range<usize>>,
    width: Pixels,
    grid: Grid,
    stand: Stand,
    // Its first line is as tall as the header, and its last one is what comes after the videos.
    list: ListState,
    next: Option<String>,
    load: Option<Task<()>>,
    more: Option<Task<()>>,
    has_more_failed: bool,
    // How much of the header has gone up.
    hidden: Pixels,
    // Where it goes by itself, once the finger has left it halfway.
    settling: Option<Spring>,
    over: Over,
    refresh: Refresh,
    // Glides to the top: the way that is left, and the one at the last frame.
    climb: Option<(Spring, f32)>,
    // Pages in a row that had nothing to show.
    empty_pages: usize,
    _subscriptions: [Subscription; 4],
}

enum State {
    Loading,
    Shown,
    // Until the person asks for more, as page after page had nothing to show.
    Paused,
    SignedOut,
    Empty { title: SharedString, text: Option<SharedString> },
    Failed,
}

enum Item {
    Video(Rc<Video>),
    Shorts(Shelf),
    Post(
        Entity<PostCard>,
        #[expect(dead_code, reason = "they listen for as long as the item is there")] [Subscription; 2],
    ),
}

impl Item {
    fn is_hidden(&self, sieve: &Sieve) -> bool {
        match self {
            Self::Video(video) => {
                (sieve.hides_shorts() && video.short.is_some()) || sieve.hides_listed(&video.listed())
            }
            Self::Shorts(shelf) => sieve.hides_shorts() || shelf.shorts.is_empty(),
            Self::Post(..) => sieve.hides_posts(),
        }
    }
}

struct Liked {
    status: LikeStatus,
    clicks: Clicks<LikeStatus>,
    since: Option<Duration>,
}

#[derive(Clone)]
enum Source {
    Feed(FeedKind),
    Topic(ExplorePage),
}

impl Source {
    async fn load(self, youtube: &YouTube) -> Result<FoundFeed> {
        match self {
            Self::Feed(kind) => youtube.feed(kind).await,
            Self::Topic(page) => Ok(youtube.explore(&page).await?.feed),
        }
    }
}

impl EventEmitter<HomeEvent> for Home {}

impl Home {
    pub fn new(kind: FeedKind, cx: &mut Context<Self>) -> Self {
        let list = ListState::new(2, ListAlignment::Top, px(OVERDRAW));
        let (this, stand) = (cx.weak_entity(), Stand::default());
        let scrolled = stand.clone();
        list.set_scroll_handler(move |event: &ListScrollEvent, _, cx| {
            scrolled.forget();
            if event.visible_range.end + EARLY >= event.count {
                let _ = this.update(cx, Self::load_more);
            }
        });
        let mut this = Self {
            backend: cx.global::<Backend>().clone(),
            kind,
            state: State::Loading,
            feed: if kind == FeedKind::Home { Feed::Home } else { Feed::Subscriptions },
            tabs: Vec::new(),
            tab_scroll: ScrollHandle::new(),
            channels: Vec::new(),
            channel_scroll: ScrollHandle::new(),
            _channels: None,
            liked: HashMap::new(),
            sieve: Sieve::new(if kind == FeedKind::Home { Spot::Home } else { Spot::Subscriptions }),
            items: Sifted::default(),
            lines: Vec::new(),
            width: px(0.0),
            grid: Grid::default(),
            stand,
            list,
            next: None,
            load: None,
            more: None,
            has_more_failed: false,
            hidden: px(0.0),
            settling: None,
            over: Over::default(),
            refresh: Refresh::new(),
            climb: None,
            empty_pages: 0,
            _subscriptions: [
                cx.observe_global::<Unseen>(|_, cx| cx.notify()),
                cx.observe_global::<Tools>(Self::follow_tools),
                cx.observe_global::<KnownWords>(|this, cx| {
                    this.set_news(this.tabs.iter().any(|tab| tab.has_news), cx);
                }),
                Tools::redraw_with_brandings(cx),
            ],
        };
        this.sieve.renew(cx.global::<Tools>().tidy());
        this.set_news(false, cx);
        this.start(cx);
        this
    }

    fn follow_tools(&mut self, cx: &mut Context<Self>) {
        if !self.sieve.renew(cx.global::<Tools>().tidy()) {
            return;
        }
        self.set_news(self.tabs.iter().any(|tab| tab.has_news), cx);
        if self.sieve.hides_chips() && matches!(self.feed, Feed::Topic(_)) {
            return self.show_feed(Feed::Home, cx);
        }
        let sieve = &self.sieve;
        for item in self.items.all_mut() {
            if let Item::Shorts(shelf) = item {
                shelf.sift(Some(sieve));
            }
        }
        self.items.sift(Some(|item: &Item| item.is_hidden(sieve)));
        self.lines.clear();
        self.stand.forget();
        self.list.reset(2);
        self.arrange();
        let is_hidden = matches!(self.state, State::Empty { .. }) && self.items.count() > 0;
        if is_hidden || matches!(self.state, State::Shown | State::Paused) {
            self.empty_pages = 0;
            self.conclude();
        }
        self.fill(cx);
        cx.notify();
    }

    // Without enough on the page, nothing scrolls and nothing else asks for more.
    fn fill(&mut self, cx: &mut Context<Self>) {
        if self.empty_pages < MAX_EMPTY_PAGES && (self.lines.len() < EARLY || self.empty_pages > 0) {
            self.load_more(cx);
        }
    }

    // Everything anew, also for somebody else.
    pub fn start(&mut self, cx: &mut Context<Self>) {
        if self.kind == FeedKind::Home {
            self.feed = Feed::Home;
        }
        self.channels.clear();
        // Nothing of the last person stays, not even until the new list is there.
        self.refresh.end(cx);
        self.load(cx);
        if self.kind != FeedKind::Home && self.backend.youtube.account().is_signed_in() {
            self.load_channels(cx);
        }
    }

    // Whether something new came out in the subscriptions.
    pub fn set_news(&mut self, has_news: bool, cx: &mut Context<Self>) {
        let subscriptions = (!SUBSCRIPTIONS_IN_BAR)
            .then(|| (word_or(Word::Subscriptions, text::lists::SUBSCRIPTIONS_SHORT.get(), cx), has_news));
        let names = [(word(Word::Home, cx), false)].into_iter().chain(subscriptions);
        let topics = TOPICS[..TOPICS_SHOWN].iter().map(|(name, _)| (word(*name, cx), false));
        let topics = topics.chain([(text::lists::MORE_TOPICS.get().into(), false)]);
        let all = names.chain(topics.filter(|_| !self.sieve.hides_chips()));
        self.tabs = all.map(|(name, has_news)| FeedTab { name, has_news }).collect();
        cx.notify();
    }

    fn feeds(&self) -> impl Iterator<Item = Feed> + use<> {
        let subscriptions = (!SUBSCRIPTIONS_IN_BAR).then_some(Feed::Subscriptions);
        let topics = if self.sieve.hides_chips() { 0 } else { TOPICS_SHOWN };
        [Feed::Home].into_iter().chain(subscriptions).chain((0..topics).map(Feed::Topic))
    }

    fn chosen(&self) -> usize {
        self.feeds().position(|feed| feed == self.feed).unwrap_or(self.tabs.len().saturating_sub(1))
    }

    fn press_tab(&mut self, index: usize, cx: &mut Context<Self>) {
        match self.feeds().nth(index) {
            Some(feed) if feed == self.feed => self.go_up(cx),
            Some(feed) => cx.emit(HomeEvent::Turn(feed)),
            None => {
                let this = cx.weak_entity();
                let entries = TOPICS.iter().enumerate().skip(TOPICS_SHOWN).map(|(topic, (name, _))| {
                    let this = this.clone();
                    let act = move |_: &mut Window, cx: &mut App| {
                        let _ = this.update(cx, |_, cx| cx.emit(HomeEvent::Turn(Feed::Topic(topic))));
                    };
                    Entry::choice(word(*name, cx), self.feed == Feed::Topic(topic), Rc::new(act))
                });
                cx.emit(HomeEvent::Offer(SheetMenu { entries: entries.collect(), ..SheetMenu::default() }));
            }
        }
    }

    // For Home, which has the topics as well.
    pub fn show_feed(&mut self, feed: Feed, cx: &mut Context<Self>) {
        if self.feed != feed {
            self.feed = feed;
            self.refresh.end(cx);
            self.load(cx);
        }
    }

    fn load_channels(&mut self, cx: &mut Context<Self>) {
        let youtube = self.backend.youtube.clone();
        let guide = self.backend.run(async move { youtube.guide().await });
        self._channels = Some(cx.spawn(async move |this, cx| {
            let guide = guide.await;
            let _ = this.update(cx, |this, cx| {
                match guide {
                    Ok(guide) => this.channels = guide.subscriptions.into_iter().map(Followed::from).collect(),
                    // The videos are what matters.
                    Err(error) => log::log!(unless_offline(&error, Level::Warn), "the channels didn't load: {error:#}"),
                }
                this.list.remeasure_items(0..1);
                cx.notify();
            });
        }));
    }

    pub fn newest(&self) -> Option<SharedString> {
        self.items.iter().find_map(|item| if let Item::Video(video) = item { Some(video.id.clone()) } else { None })
    }

    fn header(&self) -> f32 {
        // One name alone says nothing.
        TOP_BAR + if self.tabs.len() > 1 { feed_tabs_height() } else { 0.0 }
    }

    // For a press on the tab that is open already.
    pub fn go_up(&mut self, cx: &mut Context<Self>) {
        let top = self.list.logical_scroll_top();
        self.stand.forget();
        if self.is_at_top() {
            // What is there stays until the new list has come.
            self.refresh.start(cx);
            self.load(cx);
        } else if cx.reduce_motion() {
            self.list.scroll_to(ListOffset::default());
            self.hidden = px(0.0);
        } else {
            // From far below it only glides the last part of the way.
            if top.item_ix > CLIMBS {
                self.list.scroll_to(ListOffset { item_ix: CLIMBS, offset_in_item: px(0.0) });
            }
            let way = self.above_top();
            let mut climb = Spring::at(way);
            climb.go(0.0, CLIMB, cx);
            self.climb = Some((climb, way));
            self.settle(0.0, cx);
        }
        cx.notify();
    }

    fn is_at_top(&self) -> bool {
        let top = self.list.logical_scroll_top();
        top.item_ix == 0 && top.offset_in_item <= px(0.0)
    }

    // How far the list is from its top, as far as that is known.
    fn above_top(&self) -> f32 {
        -f32::from(self.list.scroll_px_offset_for_scrollbar().y)
    }

    fn settle(&mut self, hidden: f32, cx: &App) {
        let mut spring = Spring::at(f32::from(self.hidden));
        spring.go(hidden, HEADER, cx);
        self.settling = Some(spring);
    }

    fn follow_motion(&mut self, window: &Window) {
        if let Some((climb, last)) = &mut self.climb {
            let now = climb.follow(window);
            self.stand.forget();
            self.list.scroll_by(px(now - *last));
            *last = now;
            if !climb.is_running() {
                self.list.scroll_to(ListOffset::default());
                self.climb = None;
            }
        }
        if let Some(settling) = self.settling {
            self.hidden = px(settling.follow(window).max(0.0));
            if !settling.is_running() {
                self.settling = None;
            }
        }
    }

    // While somebody waits for it with the circle, the old list stays.
    fn load(&mut self, cx: &mut Context<Self>) {
        let topic = match self.feed {
            Feed::Topic(topic) => TOPICS.get(topic).and_then(|(_, address)| page_link(address)),
            Feed::Home | Feed::Subscriptions => None,
        };
        let source = match topic {
            Some(PageLink::Explore(page)) => Source::Topic(page),
            _ => Source::Feed(self.kind),
        };
        let keeps = self.refresh.is_loading() && matches!(self.state, State::Shown | State::Paused);
        if !keeps {
            self.clear();
        }
        if self.kind != FeedKind::Home && !self.backend.youtube.account().is_signed_in() {
            self.state = State::SignedOut;
            self.load = None;
            self.refresh.end(cx);
            return cx.notify();
        }
        let youtube = self.backend.youtube.clone();
        let feed = self.backend.run(async move { source.load(&youtube).await });
        self.load = Some(cx.spawn(async move |this, cx| {
            let feed = feed.await;
            let _ = this.update(cx, |this, cx| {
                this.refresh.end(cx);
                match feed {
                    Ok(feed) => {
                        if keeps {
                            this.clear();
                        }
                        this.show(feed, cx);
                        this.fill(cx);
                        cx.emit(HomeEvent::Loaded);
                    }
                    Err(error) => {
                        log::log!(unless_offline(&error, Level::Error), "{:?} didn't load: {error:#}", this.kind);
                        if keeps {
                            cx.emit(HomeEvent::Say(text::lists::NOT_REFRESHED.get().into()));
                        } else {
                            this.state = State::Failed;
                        }
                    }
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn clear(&mut self) {
        self.liked.clear();
        self.state = State::Loading;
        self.items.clear();
        self.lines.clear();
        self.stand.forget();
        self.list.reset(2);
        self.hidden = px(0.0);
        self.next = None;
        self.more = None;
        self.has_more_failed = false;
        self.empty_pages = 0;
    }

    fn show(&mut self, mut feed: FoundFeed, cx: &mut Context<Self>) {
        let message = feed.message.take();
        self.next = feed.next.take();
        self.add(feed.sections, cx);
        self.conclude();
        if let (0, None, Some(message)) = (self.items.count(), &self.next, message) {
            self.state = State::Empty { title: message.title.into(), text: message.text.map(Into::into) };
        }
    }

    // What there is to see, now that a page has come or that the person hides something else.
    fn conclude(&mut self) {
        self.state = if self.next.is_some() {
            if self.empty_pages < MAX_EMPTY_PAGES { State::Shown } else { State::Paused }
        } else if !self.items.is_empty() {
            State::Shown
        } else {
            let is_hidden = self.items.count() > 0;
            let title = if is_hidden { text::lists::TIDIED_AWAY } else { text::common::NOTHING_HERE };
            State::Empty { title: title.get().into(), text: None }
        };
    }

    fn load_more(&mut self, cx: &mut Context<Self>) {
        if self.more.is_some() || self.has_more_failed || matches!(self.state, State::Paused) {
            return;
        }
        let Some(token) = self.next.clone() else { return };
        let youtube = self.backend.youtube.clone();
        let feed = self.backend.run(async move { youtube.more_feed(&token).await });
        self.more = Some(cx.spawn(async move |this, cx| {
            let feed = feed.await;
            let _ = this.update(cx, |this, cx| {
                this.more = None;
                match feed {
                    Ok(feed) => {
                        this.next = feed.next;
                        this.add(feed.sections, cx);
                        this.conclude();
                        this.fill(cx);
                    }
                    Err(error) => {
                        log::log!(
                            unless_offline(&error, Level::Warn),
                            "more of {:?} didn't load: {error:#}",
                            this.kind
                        );
                        this.has_more_failed = true;
                    }
                }
                cx.notify();
            });
        }));
    }

    fn add(&mut self, sections: Vec<Section>, cx: &mut Context<Self>) {
        let mut items = Vec::new();
        for section in sections {
            let mut shorts = Vec::new();
            for card in section.cards {
                let video = match card {
                    Card::Short(short) => {
                        shorts.push(Rc::new(short.into()));
                        None
                    }
                    Card::Video(video) => Some(video.into()),
                    Card::Trailer(trailer) => Some(trailer.video.into()),
                    Card::Playlist(playlist) => mix_or_first_of(playlist),
                    Card::Post(post) => {
                        let post = cx.new(|cx| PostCard::new(*post, false, cx));
                        let subscriptions = [
                            cx.subscribe(&post, |_, _, event: &PageEvent, cx| cx.emit(HomeEvent::Page(event.clone()))),
                            cx.observe(&post, |this, post, cx| this.remeasure_post(&post, cx)),
                        ];
                        items.push(Item::Post(post, subscriptions));
                        None
                    }
                    Card::Channel(_) | Card::Game(_) => None,
                };
                items.extend(video.map(|video| Item::Video(Rc::new(video))));
            }
            if !shorts.is_empty() {
                let title = section.title.map_or_else(|| word(Word::Shorts, cx), Into::into);
                items.push(Item::Shorts(Shelf::new(title, shorts, Some(&self.sieve))));
            }
        }
        let old = self.items.len();
        let sieve = &self.sieve;
        self.items.extend(items, Some(|item: &Item| item.is_hidden(sieve)));
        self.empty_pages = if self.items.len() == old { self.empty_pages + 1 } else { 0 };
        self.arrange();
    }

    // The last line can get more videos, and those before it stay as they are.
    fn arrange(&mut self) {
        let old = self.lines.len();
        let mut from = self.lines.pop().map_or(0, |line| line.start);
        let kept = self.lines.len();
        while from < self.items.len() {
            let is_video = |item: &Item| matches!(item, Item::Video(_));
            let videos = self.items[from..].iter().take(self.grid.columns).take_while(|item| is_video(item)).count();
            let line = from..from + videos.max(1);
            from = line.end;
            self.lines.push(line);
        }
        self.list.splice(kept + 1..old + 1, self.lines.len() - kept);
    }

    // A poll grows once somebody has voted.
    fn remeasure_post(&self, post: &Entity<PostCard>, cx: &mut Context<Self>) {
        let is_it = |item: &Item| matches!(item, Item::Post(known, _) if known == post);
        let place = self.items.iter().position(is_it);
        let line = place.and_then(|place| self.lines.iter().position(|line| line.contains(&place)));
        if let Some(line) = line {
            self.list.remeasure_items(line + 1..line + 2);
        }
        cx.notify();
    }

    fn follow_width(&mut self, width: f32, is_large: bool) {
        let grid = Grid::cards(width, is_large);
        if self.width == px(width) && self.grid == grid {
            return;
        }
        self.width = px(width);
        self.stand.note(&self.list, &self.lines, 1);
        let had = replace(&mut self.grid, grid);
        if had.columns != grid.columns {
            self.lines.clear();
            self.list.reset(2);
            self.arrange();
        }
        self.stand.find(&self.list, &self.lines, 1);
    }

    fn render_line(&self, line: usize, width: f32, cx: &Context<Self>) -> AnyElement {
        let Some(items) = self.lines.get(line).and_then(|line| self.items.get(line.clone())) else {
            return div().into_any_element();
        };
        if let [Item::Shorts(shelf)] = items {
            let (this, asker) = (cx.weak_entity(), cx.weak_entity());
            let open = move |short: &Rc<Video>, _: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |_, cx| cx.emit(HomeEvent::Open(short.clone())));
            };
            let ask = move |short: &Rc<Video>, _: &mut Window, cx: &mut App| {
                let _ = asker.update(cx, |_, cx| cx.emit(HomeEvent::Menu(short.clone())));
            };
            let shelf = shelf.view(line, self.grid.columns, width - 2.0 * self.grid.side, open, ask, cx);
            return div().w_full().px(px(self.grid.side)).child(shelf).into_any_element();
        }
        if let [Item::Post(post, _)] = items {
            return in_the_middle(post.clone(), &self.grid);
        }
        let width = self.grid.cell(width);
        let videos = items.iter().enumerate().filter_map(|(column, item)| {
            let Item::Video(video) = item else { return None };
            let index = line * self.grid.columns + column;
            if let Some(card) = gone_card(index, video, || Self::follows_wishes(cx), cx.global()) {
                return Some(div().flex_none().w(px(width)).child(card));
            }
            let this = cx.weak_entity();
            let card = if self.kind == FeedKind::Home {
                let liked = self.liked.get(&video.id);
                let rating = liked.map_or(LikeStatus::None, |liked| liked.status);
                let on_deed = move |deed: Deed, video: &Rc<Video>, _: &mut Window, cx: &mut App| {
                    let _ = this.update(cx, |this, cx| this.on_deed(deed, video, cx));
                };
                home_card(
                    index,
                    video,
                    (width, self.grid.radius),
                    rating,
                    liked.and_then(|liked| liked.since),
                    on_deed,
                    cx,
                )
            } else {
                let (opener, asker) = (this.clone(), this.clone());
                let channel = video.channel_id.clone().map(|id| {
                    move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                        let _ = this.update(cx, |_, cx| cx.emit(HomeEvent::Channel(id.clone())));
                    }
                });
                video_row(
                    index,
                    video,
                    (width, self.grid.radius),
                    move |video, _, cx| {
                        let _ = opener.update(cx, |_, cx| cx.emit(HomeEvent::Open(video.clone())));
                    },
                    move |video, _, cx| {
                        let _ = asker.update(cx, |this, cx| this.ask(video, cx));
                    },
                    channel,
                    cx,
                )
            };
            Some(div().flex_none().w(px(width)).child(card))
        });
        self.grid.line().children(videos).into_any_element()
    }

    fn ask(&mut self, video: &Rc<Video>, cx: &mut Context<Self>) {
        let wishes = wishes(video, &Self::follows_wishes(cx), cx);
        cx.emit(HomeEvent::Page(PageEvent::OfferWith(video.clone(), wishes)));
    }

    // For when a video goes, or comes back.
    fn follows_wishes(cx: &Context<Self>) -> OnChange {
        let this = cx.weak_entity();
        Rc::new(move |cx| {
            let _ = this.update(cx, |this, cx| {
                this.list.remeasure_items(1..this.lines.len() + 1);
                cx.notify();
            });
        })
    }

    fn on_deed(&mut self, deed: Deed, video: &Rc<Video>, cx: &mut Context<Self>) {
        let video = video.clone();
        match deed {
            Deed::Open => cx.emit(HomeEvent::Open(video)),
            Deed::Channel => {
                if let Some(id) = video.channel_id.clone() {
                    cx.emit(HomeEvent::Channel(id));
                }
            }
            Deed::Like => self.like(&video, cx),
            Deed::Comments => cx.emit(HomeEvent::Comments(video)),
            Deed::Save => cx.emit(HomeEvent::Save(video)),
            Deed::More => self.ask(&video, cx),
        }
    }

    fn like(&mut self, video: &Video, cx: &mut Context<Self>) {
        let Some(who) = self.backend.youtube.account().identity() else {
            return cx.emit(HomeEvent::Needs(NeedsAccount::Like));
        };
        let id = video.id.clone();
        let liked = self.liked.entry(id.clone()).or_insert_with(|| Liked {
            status: LikeStatus::None,
            clicks: Clicks::new(LikeStatus::None),
            since: None,
        });
        let is_liked = liked.status == LikeStatus::Liked;
        liked.status = if is_liked { LikeStatus::None } else { LikeStatus::Liked };
        liked.since = (!is_liked).then(|| cx.animation_clock());
        if !is_liked {
            haptic(Haptic::Confirm);
        }
        let sent = rate(&liked.clicks, &self.backend, who, id.clone(), liked.status, cx);
        cx.spawn(async move |this, cx| {
            let Some(rated) = sent.await else { return };
            let _ = this.update(cx, |this, cx| {
                if let Some(liked) = this.liked.get_mut(&id) {
                    liked.status = rated.value;
                }
                if let Some(trouble) = rated.trouble {
                    cx.emit(HomeEvent::Say(trouble));
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn render_waiting(&self, width: f32, theme: &Theme) -> AnyElement {
        let width = self.grid.cell(width);
        let one = || match self.kind {
            FeedKind::Home => waiting_card(width, theme).into_any_element(),
            _ => waiting_row(width, theme).into_any_element(),
        };
        if !self.grid.is_large() {
            return one();
        }
        let all = (0..self.grid.columns).map(|_| div().flex_none().w(px(width)).child(one()));
        self.grid.line().children(all).into_any_element()
    }

    fn render_end(&self, width: f32, cx: &Context<Self>) -> AnyElement {
        let theme = cx.global::<Theme>();
        let end = div().w_full().pb(px(LAST_SPACE));
        match self.state {
            State::Loading => end.children((0..3).map(|_| self.render_waiting(width, theme))).into_any_element(),
            State::Shown if self.has_more_failed => end
                .child(self.render_retry(
                    text::watch::MORE_NOT_LOADED.get(),
                    cx.listener(|this, _, _, cx| {
                        this.has_more_failed = false;
                        this.load_more(cx);
                        cx.notify();
                    }),
                    cx,
                ))
                .into_any_element(),
            State::Shown if self.next.is_some() => end.child(self.render_waiting(width, theme)).into_any_element(),
            State::Paused => {
                let more = wide_button("go-on", text::lists::LOAD_MORE.get(), theme).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.empty_pages = 0;
                        this.state = State::Shown;
                        this.load_more(cx);
                        cx.notify();
                    },
                ));
                let words =
                    div().text_size(px(16.0)).font_weight(FontWeight::MEDIUM).child(text::common::NOTHING_NEW.get());
                end.child(div().py(px(48.0)).flex().flex_col().items_center().gap_4().child(words).child(more))
                    .into_any_element()
            }
            _ => end.into_any_element(),
        }
    }

    fn render_retry(
        &self,
        text: &'static str,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
        cx: &Context<Self>,
    ) -> Div {
        let theme = cx.global::<Theme>();
        div()
            .w_full()
            .p_6()
            .flex()
            .flex_col()
            .items_center()
            .gap_4()
            .text_center()
            .text_size(px(14.0))
            .line_height(px(20.0))
            .child(div().w_full().child(text))
            .child(
                div()
                    .id("try-again")
                    .role(Role::Button)
                    .aria_label(text::common::TRY_AGAIN.get())
                    .tall(36.0)
                    .px_4()
                    .flex()
                    .items_center()
                    .rounded_full()
                    .bg(theme.chip)
                    .lights_up(theme)
                    .on_click(on_click)
                    .child(text::common::TRY_AGAIN.get()),
            )
    }

    fn render_way_to_downloads(&self, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        let has_any = !DownloadList::of(cx).read(cx).known().snapshot().items.is_empty();
        let button = wide_button("to-downloads", text::lists::TO_DOWNLOADS.get(), cx.global::<Theme>());
        has_any.then(|| button.on_click(cx.listener(|_, _, _, cx| cx.emit(HomeEvent::Downloads))))
    }

    fn ground(&self, theme: &Theme) -> Rgba {
        if self.kind == FeedKind::Home { ground(theme) } else { theme.background }
    }

    fn render_header(&self, safe: Edges<Pixels>, theme: &Theme, cx: &Context<Self>) -> impl IntoElement + use<> {
        let (searcher, chooser, bell) = (cx.weak_entity(), cx.weak_entity(), cx.weak_entity());
        div()
            .absolute()
            .top(-self.hidden)
            .left_0()
            .w_full()
            .pt(safe.top)
            .pl(safe.left)
            .pr(safe.right)
            .bg(self.ground(theme))
            .occlude()
            .child(top_bar(
                (!hides(Part::Bell, cx))
                    .then(|| cx.global::<Unseen>().0.clone().filter(|_| !hides(Part::BellCount, cx))),
                theme,
                cx,
                move |_, cx| {
                    let _ = bell.update(cx, |_, cx| cx.emit(HomeEvent::Bell));
                },
                move |_, cx| {
                    let _ = searcher.update(cx, |_, cx| cx.emit(HomeEvent::Search));
                },
            ))
            .when(self.header() > TOP_BAR, |header| {
                header.child(feed_tabs(&self.tabs, self.chosen(), &self.tab_scroll, theme, move |index, _, cx| {
                    let _ = chooser.update(cx, |this, cx| this.press_tab(index, cx));
                }))
            })
    }

    // What the header covers, and the channels.
    fn render_first(&self, header: Pixels, cx: &Context<Self>) -> AnyElement {
        let this = cx.weak_entity();
        let strip = (!self.channels.is_empty()).then(|| {
            channel_strip(&self.channels, &self.channel_scroll, cx.global(), move |id, _, cx| {
                let _ = this.update(cx, |_, cx| cx.emit(HomeEvent::Channel(id.clone())));
            })
        });
        div().w_full().pt(header).children(strip).into_any_element()
    }

    // The header goes up with the videos, and comes back as soon as they go down again. Nothing leaves it halfway.
    fn watch_scroll(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let this = cx.weak_entity();
        canvas(
            |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |_, hitbox, window, _| {
                window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
                    if phase != DispatchPhase::Capture || !hitbox.id.should_handle_scroll(window) {
                        return;
                    }
                    let way = event.delta.pixel_delta(px(20.0)).y;
                    let has_ended = matches!(event.touch_phase, TouchPhase::Ended | TouchPhase::Cancelled)
                        || event.source == ScrollSource::Pointer;
                    let _ = this.update(cx, |this, cx| {
                        if way != px(0.0) {
                            this.climb = None;
                            this.settling = None;
                            this.hidden = (this.hidden - way).clamp(px(0.0), px(this.header()));
                        }
                        // The last event can still have a way in it. A throw that follows takes this back.
                        if has_ended && this.hidden > px(0.0) && this.hidden < px(this.header()) {
                            let is_near_top = this.list.logical_scroll_top().item_ix == 0;
                            let is_gone = !is_near_top && this.hidden > px(this.header() / 2.0);
                            this.settle(if is_gone { this.header() } else { 0.0 }, cx);
                            cx.notify();
                        }
                    });
                });
            },
        )
        .absolute()
        .inset_0()
    }

    // Above the list, so that it hears of a finger first.
    fn pull_area(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let (this, puller) = (cx.weak_entity(), cx.weak_entity());
        self.over.area(
            move |cx| this.read_with(cx, |this, _| this.is_at_top()).unwrap_or(false),
            move |pulled, window, cx| {
                let _ = puller.update(cx, |this, cx| {
                    if this.refresh.on_pull(pulled, cx) {
                        this.load(cx);
                    }
                    window.redraw_view(cx.entity_id());
                });
            },
        )
    }
}

impl Render for Home {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (safe, width) = (page_insets(window), page_width(window));
        self.follow_width(width, is_large(window));
        self.follow_motion(window);
        let top = self.list.logical_scroll_top();
        if top.item_ix == 0 {
            self.hidden = self.hidden.min(top.offset_in_item.max(px(0.0)));
        }
        let theme = cx.global::<Theme>().clone();
        let above = safe.top;
        let header = px(self.header());
        let middle = match &self.state {
            State::Empty { title, text } => Some(message(None, title.clone(), text.clone(), &theme).into_any_element()),
            State::SignedOut => {
                let button = wide_button("sign-in", word(Word::SignIn, cx), &theme)
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(HomeEvent::SignIn)));
                let title = text::account::SUBSCRIPTIONS_OFFER.get().into();
                Some(message(Some(Icon::Subscriptions), title, None, &theme).child(button).into_any_element())
            }
            State::Failed => Some(
                div()
                    .size_full()
                    .flex()
                    .items_center()
                    .child(self.render_retry(
                        text::common::SOMETHING_WRONG.get(),
                        cx.listener(|this, _, _, cx| this.load(cx)),
                        cx,
                    ))
                    .flex_col()
                    .justify_center()
                    .children(self.render_way_to_downloads(cx))
                    .into_any_element(),
            ),
            State::Loading | State::Shown | State::Paused => None,
        };
        div()
            .relative()
            .size_full()
            .overflow_hidden()
            .bg(self.ground(&theme))
            .child(match middle {
                Some(middle) => {
                    div().size_full().pt(header).pb(px(TABS) + bar_height(window)).child(middle).into_any_element()
                }
                None => list(
                    self.list.clone(),
                    cx.processor(move |this, index: usize, _, cx| match index.checked_sub(1) {
                        None => this.render_first(above + header, cx),
                        Some(line) if line == this.lines.len() => this.render_end(width, cx),
                        Some(line) => this.render_line(line, width, cx),
                    }),
                )
                .size_full()
                .pl(safe.left)
                .pr(safe.right)
                .pb(bar_height(window))
                .into_any_element(),
            })
            .child(self.watch_scroll(cx))
            .child(self.pull_area(cx))
            .children(self.refresh.view(above + header - self.hidden, &theme, window))
            .child(self.render_header(safe, &theme, cx))
            // Whatever the header leaves free, the clock and the battery stay readable.
            .child(div().absolute().top_0().left_0().w_full().h(above).bg(self.ground(&theme)))
    }
}
