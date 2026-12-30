use std::mem::take;
use std::ops::Range;
use std::rc::Rc;

use anyhow::Result;
use ferristube_backend::Backend;
use ferristube_innertube::{
    Card, Chip as FoundChip, ExplorePage, Feed, FeedKind, PageLink, Section, YouTube, page_link,
};
use ferristube_tidy::{Part, Sieve, Sifted, Spot};
use ferristube_ui::icons::Icon;
use ferristube_ui::theme::Theme;
use gpui::prelude::*;
use gpui::{
    AnyElement, App, ClickEvent, Context, DispatchPhase, Div, Edges, Entity, EventEmitter, HitboxBehavior,
    ListAlignment, ListOffset, ListScrollEvent, ListState, Pixels, Role, ScrollEvent, ScrollHandle, SharedString,
    Subscription, Task, Window, canvas, div, list, px,
};

use crate::bell::Unseen;
use crate::chips::{CHIPS, chips};
use crate::destination::PageEvent;
use crate::downloads::DownloadList;
use crate::post::PostCard;
use crate::shorts_shelf::Shelf;
use crate::soon::{message, wide_button};
use crate::tabs::TABS;
use crate::tools::{Tools, hides};
use crate::top_bar::{TOP_BAR, top_bar};
use crate::video::{Video, first_of};
use crate::video_row::{video_row, waiting_row};

// Drawn past the edges of the screen, so that a thrown list has its pictures in time.
const OVERDRAW: f32 = 800.0;
// This many lines before the end, more is asked for.
const EARLY: usize = 5;
// From here on, videos stand side by side, as wide as this at least.
const COLUMN: f32 = 360.0;
// So many pages in a row may have nothing to show before it stops asking.
const MAX_EMPTY_PAGES: usize = 3;
// The small player mustn't cover the last video for good.
const LAST_SPACE: f32 = 140.0;

// What YouTube shows to people that it knows nothing about, since their Home is empty.
const TOPICS: [(&str, &str); 4] = [
    ("Music", "https://www.youtube.com/music"),
    ("Live", "https://www.youtube.com/live"),
    ("Gaming", "https://www.youtube.com/gaming"),
    ("Podcasts", "https://www.youtube.com/podcasts"),
];

pub enum HomeEvent {
    // What a post asks for.
    Page(PageEvent),
    Bell,
    Open(Rc<Video>),
    Menu(Rc<Video>),
    Search,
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
    chips: Vec<Chip>,
    chosen: usize,
    chip_scroll: ScrollHandle,
    sieve: Sieve,
    items: Sifted<Item>,
    // Which of the items each line of the list shows.
    lines: Vec<Range<usize>>,
    columns: usize,
    // Its first line is as tall as the header, and its last one is what comes after the videos.
    list: ListState,
    next: Option<String>,
    load: Option<Task<()>>,
    more: Option<Task<()>>,
    has_more_failed: bool,
    // How much of the header has gone up.
    hidden: Pixels,
    // Pages in a row that had nothing to show.
    empty_pages: usize,
    _subscriptions: [Subscription; 3],
}

enum State {
    Loading,
    Shown,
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

struct Chip {
    name: SharedString,
    source: Source,
}

#[derive(Clone)]
enum Source {
    Feed(FeedKind),
    Token(String),
    Topic(ExplorePage),
}

impl Source {
    async fn load(self, youtube: &YouTube) -> Result<Feed> {
        match self {
            Self::Feed(kind) => youtube.feed(kind).await,
            Self::Token(token) => youtube.more_feed(&token).await,
            Self::Topic(page) => Ok(youtube.explore(&page).await?.feed),
        }
    }
}

impl EventEmitter<HomeEvent> for Home {}

impl Home {
    pub fn new(kind: FeedKind, cx: &mut Context<Self>) -> Self {
        let list = ListState::new(2, ListAlignment::Top, px(OVERDRAW));
        let this = cx.weak_entity();
        list.set_scroll_handler(move |event: &ListScrollEvent, _, cx| {
            if event.visible_range.end + EARLY >= event.count {
                let _ = this.update(cx, Self::load_more);
            }
        });
        let mut this = Self {
            backend: cx.global::<Backend>().clone(),
            kind,
            state: State::Loading,
            chips: Vec::new(),
            chosen: 0,
            chip_scroll: ScrollHandle::new(),
            sieve: Sieve::new(if kind == FeedKind::Home { Spot::Home } else { Spot::Subscriptions }),
            items: Sifted::default(),
            lines: Vec::new(),
            columns: 1,
            list,
            next: None,
            load: None,
            more: None,
            has_more_failed: false,
            hidden: px(0.0),
            empty_pages: 0,
            _subscriptions: [
                cx.observe_global::<Unseen>(|_, cx| cx.notify()),
                cx.observe_global::<Tools>(Self::follow_tools),
                Tools::redraw_with_brandings(cx),
            ],
        };
        this.sieve.renew(cx.global::<Tools>().tidy());
        this.start(cx);
        this
    }

    fn follow_tools(&mut self, cx: &mut Context<Self>) {
        if !self.sieve.renew(cx.global::<Tools>().tidy()) {
            return;
        }
        let sieve = &self.sieve;
        for item in self.items.all_mut() {
            if let Item::Shorts(shelf) = item {
                shelf.sift(Some(sieve));
            }
        }
        self.items.sift(Some(|item: &Item| item.is_hidden(sieve)));
        self.lines.clear();
        self.list.reset(2);
        self.arrange();
        self.fill(cx);
        cx.notify();
    }

    // Without enough on the page, nothing scrolls and nothing else asks for more.
    fn fill(&mut self, cx: &mut Context<Self>) {
        if self.lines.len() < EARLY && self.empty_pages < MAX_EMPTY_PAGES {
            self.load_more(cx);
        }
    }

    // Everything anew, also for somebody else.
    pub fn start(&mut self, cx: &mut Context<Self>) {
        self.chips.clear();
        self.chosen = 0;
        self.load(Source::Feed(self.kind), cx);
    }

    pub fn newest(&self) -> Option<SharedString> {
        self.items.iter().find_map(|item| if let Item::Video(video) = item { Some(video.id.clone()) } else { None })
    }

    fn header(&self) -> f32 {
        // Home's chips come a moment after the page, and nothing should jump then.
        let has_chips = self.kind == FeedKind::Home || !self.chips.is_empty();
        TOP_BAR + if has_chips && !self.sieve.hides_chips() { CHIPS } else { 0.0 }
    }

    // For a press on the tab that is open already.
    pub fn go_up(&mut self, cx: &mut Context<Self>) {
        let is_at_top = self.list.logical_scroll_top().item_ix == 0;
        self.hidden = px(0.0);
        self.list.scroll_to(ListOffset::default());
        if is_at_top {
            self.reload(cx);
        }
        cx.notify();
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        let source = self.chips.get(self.chosen).map_or(Source::Feed(self.kind), |chip| chip.source.clone());
        self.load(source, cx);
    }

    fn choose(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(chip) = self.chips.get(index) else { return };
        let source = chip.source.clone();
        self.chosen = index;
        self.load(source, cx);
    }

    fn load(&mut self, source: Source, cx: &mut Context<Self>) {
        self.state = State::Loading;
        self.items.clear();
        self.lines.clear();
        self.list.reset(2);
        self.hidden = px(0.0);
        self.next = None;
        self.more = None;
        self.has_more_failed = false;
        self.empty_pages = 0;
        if self.kind != FeedKind::Home && !self.backend.youtube.account().is_signed_in() {
            self.state = State::SignedOut;
            self.load = None;
            return cx.notify();
        }
        let youtube = self.backend.youtube.clone();
        let is_first = matches!(source, Source::Feed(_));
        let feed = self.backend.run(async move { source.load(&youtube).await });
        self.load = Some(cx.spawn(async move |this, cx| {
            let feed = feed.await;
            let _ = this.update(cx, |this, cx| {
                match feed {
                    Ok(feed) => {
                        this.show(feed, is_first, cx);
                        this.fill(cx);
                        cx.emit(HomeEvent::Loaded);
                    }
                    Err(error) => {
                        log::error!("{:?} didn't load: {error:#}", this.kind);
                        this.state = State::Failed;
                    }
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn show(&mut self, mut feed: Feed, is_first: bool, cx: &mut Context<Self>) {
        if is_first {
            self.set_chips(take(&mut feed.chips));
        }
        let message = feed.message.take();
        self.next = feed.next.take();
        self.add(feed.sections, cx);
        self.state = match message {
            _ if self.items.count() > 0 || self.next.is_some() => State::Shown,
            Some(message) => State::Empty { title: message.title.into(), text: message.text.map(Into::into) },
            None => State::Empty { title: "There's nothing here yet".into(), text: None },
        };
    }

    fn set_chips(&mut self, sent: Vec<FoundChip>) {
        self.chosen = sent.iter().position(|chip| chip.is_selected).unwrap_or(0);
        self.chips = sent
            .into_iter()
            .map(|chip| Chip {
                name: chip.name.into(),
                source: chip.token.map_or(Source::Feed(self.kind), Source::Token),
            })
            .collect();
        if self.chips.is_empty() && self.kind == FeedKind::Home {
            let topics = TOPICS.into_iter().filter_map(|(name, address)| match page_link(address)? {
                PageLink::Explore(page) => Some(Chip { name: name.into(), source: Source::Topic(page) }),
                _ => None,
            });
            self.chips.push(Chip { name: "All".into(), source: Source::Feed(self.kind) });
            self.chips.extend(topics);
        }
    }

    fn load_more(&mut self, cx: &mut Context<Self>) {
        if self.more.is_some() || self.has_more_failed {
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
                        this.fill(cx);
                    }
                    Err(error) => {
                        log::warn!("more of {:?} didn't load: {error:#}", this.kind);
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
                    Card::Playlist(playlist) => first_of(playlist),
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
                let title = section.title.map_or_else(|| "Shorts".into(), Into::into);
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
            let videos = self.items[from..].iter().take(self.columns).take_while(|item| is_video(item)).count();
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

    fn follow_width(&mut self, width: f32) {
        #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a screen has few columns")]
        let columns = (width / COLUMN).clamp(1.0, 4.0) as usize;
        if self.columns != columns {
            self.columns = columns;
            self.lines.clear();
            self.list.reset(2);
            self.arrange();
        }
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
            return shelf.view(line, self.columns, width, open, ask, cx).into_any_element();
        }
        if let [Item::Post(post, _)] = items {
            return post.clone().into_any_element();
        }
        let width = width / self.columns as f32;
        let videos = items.iter().enumerate().filter_map(|(column, item)| {
            let Item::Video(video) = item else { return None };
            let (opener, asker) = (cx.weak_entity(), cx.weak_entity());
            let channel = video.channel_id.clone().map(|id| {
                let goer = cx.weak_entity();
                move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                    let _ = goer.update(cx, |_, cx| cx.emit(HomeEvent::Channel(id.clone())));
                }
            });
            Some(div().flex_none().w(px(width)).child(video_row(
                line * self.columns + column,
                video,
                width,
                move |video, _, cx| {
                    let _ = opener.update(cx, |_, cx| cx.emit(HomeEvent::Open(video.clone())));
                },
                move |video, _, cx| {
                    let _ = asker.update(cx, |_, cx| cx.emit(HomeEvent::Menu(video.clone())));
                },
                channel,
                cx,
            )))
        });
        div().w_full().flex().children(videos.collect::<Vec<_>>()).into_any_element()
    }

    fn render_end(&self, width: f32, cx: &Context<Self>) -> AnyElement {
        let theme = cx.global::<Theme>();
        let end = div().w_full().pb(px(LAST_SPACE));
        match self.state {
            State::Loading => {
                end.children((0..3).map(|_| waiting_row(width / self.columns as f32, theme))).into_any_element()
            }
            State::Shown if self.has_more_failed => end
                .child(self.render_retry(
                    "Couldn't load more videos.",
                    cx.listener(|this, _, _, cx| {
                        this.has_more_failed = false;
                        this.load_more(cx);
                        cx.notify();
                    }),
                    cx,
                ))
                .into_any_element(),
            State::Shown if self.next.is_some() => {
                end.child(waiting_row(width / self.columns as f32, theme)).into_any_element()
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
        let pressed = theme.chip_hover;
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
                    .aria_label("Try again")
                    .h(px(36.0))
                    .px_4()
                    .flex()
                    .items_center()
                    .rounded_full()
                    .bg(theme.chip)
                    .active(move |button| button.bg(pressed))
                    .on_click(on_click)
                    .child("Try again"),
            )
    }

    fn render_way_to_downloads(&self, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        let has_any = !DownloadList::of(cx).read(cx).known().snapshot().items.is_empty();
        let button = wide_button("to-downloads", "Downloads", cx.global::<Theme>());
        has_any.then(|| button.on_click(cx.listener(|_, _, _, cx| cx.emit(HomeEvent::Downloads))))
    }

    fn render_header(&self, safe: Edges<Pixels>, theme: &Theme, cx: &Context<Self>) -> impl IntoElement + use<> {
        let (searcher, chooser, bell) = (cx.weak_entity(), cx.weak_entity(), cx.weak_entity());
        let names = self.chips.iter().map(|chip| chip.name.clone());
        div()
            .absolute()
            .top(-self.hidden)
            .left_0()
            .w_full()
            .pt(safe.top)
            .pl(safe.left)
            .pr(safe.right)
            .bg(theme.background)
            .occlude()
            .child(top_bar(
                (!hides(Part::Bell, cx))
                    .then(|| cx.global::<Unseen>().0.clone().filter(|_| !hides(Part::BellCount, cx))),
                theme,
                move |_, cx| {
                    let _ = bell.update(cx, |_, cx| cx.emit(HomeEvent::Bell));
                },
                move |_, cx| {
                    let _ = searcher.update(cx, |_, cx| cx.emit(HomeEvent::Search));
                },
            ))
            .when(self.header() > TOP_BAR, |header| {
                header.child(chips(names, self.chosen, &self.chip_scroll, theme, move |index, _, cx| {
                    let _ = chooser.update(cx, |this, cx| this.choose(index, cx));
                }))
            })
    }

    // The header goes up with the videos, and comes back as soon as they go down again.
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
                    if way != px(0.0) {
                        let _ = this.update(cx, |this, _| {
                            this.hidden = (this.hidden - way).clamp(px(0.0), px(this.header()));
                        });
                    }
                });
            },
        )
        .absolute()
        .inset_0()
    }
}

impl Render for Home {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let safe = window.insets().safe_area;
        let width = f32::from(window.viewport_size().width - safe.left - safe.right);
        self.follow_width(width);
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
                let button = wide_button("sign-in", "Sign in", &theme)
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(HomeEvent::SignIn)));
                let title = "Don't miss new videos".into();
                Some(message(Some(Icon::Subscriptions), title, None, &theme).child(button).into_any_element())
            }
            State::Failed => Some(
                div()
                    .size_full()
                    .flex()
                    .items_center()
                    .child(self.render_retry(
                        "Something went wrong. Check your connection and try again.",
                        cx.listener(|this, _, _, cx| this.reload(cx)),
                        cx,
                    ))
                    .flex_col()
                    .justify_center()
                    .children(self.render_way_to_downloads(cx))
                    .into_any_element(),
            ),
            State::Loading | State::Shown => None,
        };
        div()
            .relative()
            .size_full()
            .overflow_hidden()
            .bg(theme.background)
            .child(match middle {
                Some(middle) => div().size_full().pt(header).pb(px(TABS)).child(middle).into_any_element(),
                None => list(
                    self.list.clone(),
                    cx.processor(move |this, index: usize, _, cx| match index.checked_sub(1) {
                        None => div().w_full().h(above + header).into_any_element(),
                        Some(line) if line == this.lines.len() => this.render_end(width, cx),
                        Some(line) => this.render_line(line, width, cx),
                    }),
                )
                .size_full()
                .pl(safe.left)
                .pr(safe.right)
                .into_any_element(),
            })
            .child(self.watch_scroll(cx))
            .child(self.render_header(safe, &theme, cx))
            // Whatever the header leaves free, the clock and the battery stay readable.
            .child(div().absolute().top_0().left_0().w_full().h(above).bg(theme.background))
    }
}
