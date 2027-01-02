use std::mem::{replace, take};
use std::ops::Range;
use std::rc::Rc;

use ferristube_backend::{Backend, Word, unless_offline, word};
use ferristube_innertube::{Card, Feed, FeedOrder, Layout, SearchResults, Section, is_mix};
use ferristube_text as text;
use ferristube_tidy::{Sieve, Sifted, Spot};
use ferristube_ui::icons::Icon;
use ferristube_ui::theme::Theme;
use gpui::prelude::*;
use gpui::{
    AnyElement, AnyView, App, ClickEvent, Context, Corners, Div, Entity, EventEmitter, FontWeight, ListAlignment,
    ListOffset, ListScrollEvent, ListState, Pixels, Role, ScrollHandle, SharedString, Subscription, Task, Window, div,
    list, px,
};
use log::Level;

use crate::channel_card::ChannelCard;
use crate::chips::chips;
use crate::destination::{Destination, PageEvent, emits};
use crate::letters::Grows;
use crate::post::PostCard;
use crate::press::Touchable;
use crate::sheet::{Entry, Menu};
use crate::shorts_shelf::{Shelf, short_card};
use crate::small_row::{small_card, small_row, waiting_small_row};
use crate::soon::wide_button;
use crate::stand::Stand;
use crate::tabs::bar_height;
use crate::tools::Tools;
use crate::trailer::Trailer;
use crate::video::{InPlaylist, Video};
use crate::video_row::{video_row, waiting_row};
use crate::wide::{Grid, ROWS, in_the_middle, is_large, page_width};

// Drawn past the edges of the screen, so that a thrown list has its pictures in time.
const OVERDRAW: f32 = 800.0;
// This many lines before the end, more is asked for.
const EARLY: usize = 5;
// The small player mustn't cover the last video for good.
const LAST_SPACE: f32 = 140.0;
// YouTube can send page after page with nothing that this app shows.
const MAX_EMPTY_PAGES: usize = 3;
// Above the items: the header, and the chips or the order.
const ABOVE: usize = 2;
// Guessed: Shorts in a row where there's nothing else, what is between them, headings, and the space around a shelf.
const SHORTS: usize = 3;
// On a large window, as wide as they would like to be.
const SHORT: f32 = 180.0;
const SHORTS_GAP: f32 = 2.0;
const HEADING: f32 = 48.0;
const SIDE: f32 = 12.0;
const SHELF_BELOW: f32 = 16.0;

// Asks for another try at what `FeedView::fail` was about, or for another order. The params are for the page it's on.
pub enum FeedEvent {
    Retry,
    Reorder(String),
}

// How the videos look, and what goes on at the end.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    // Across the page, as in Home.
    Wide,
    // The picture beside the words, as on a channel.
    Small,
    // Wide, from a search.
    Search,
}

// A list of everything that YouTube sends, with more while it scrolls.
pub struct FeedView {
    backend: Backend,
    kind: Kind,
    header: Option<AnyView>,
    chips: Vec<Chip>,
    chosen: usize,
    chip_scroll: ScrollHandle,
    orders: Vec<FeedOrder>,
    // As it came, for the chip without a token that was open already.
    first_page: Option<Feed>,
    sieve: Option<Sieve>,
    items: Sifted<Item>,
    // Which of the items each line shows.
    lines: Vec<Range<usize>>,
    width: Pixels,
    grid: Grid,
    is_large: bool,
    stand: Stand,
    list: ListState,
    next: Option<String>,
    empty_pages: usize,
    state: State,
    load: Option<Task<()>>,
    _subscriptions: [Subscription; 2],
}

struct Chip {
    name: SharedString,
    token: Option<String>,
}

#[derive(Clone, PartialEq, Eq)]
enum State {
    Loading,
    Shown,
    Empty(SharedString),
    Failed,
    // The page after what is there.
    MoreFailed,
    // Until the person asks for more.
    Paused,
}

enum Item {
    Heading {
        title: SharedString,
        subtitle: Option<SharedString>,
        more: Option<(SharedString, Destination)>,
    },
    Video(Rc<Video>),
    Playlist(Rc<Video>, PageEvent),
    // One of many.
    Short(Rc<Video>),
    Shorts(Shelf),
    Shelf {
        cards: Vec<(Rc<Video>, PageEvent)>,
        scroll: ScrollHandle,
    },
    Channel(ChannelCard),
    Post(
        Entity<PostCard>,
        #[expect(dead_code, reason = "they listen for as long as the item is there")] [Subscription; 2],
    ),
    Trailer(Entity<Trailer>, #[expect(dead_code, reason = "it listens for as long as the item is there")] Subscription),
}

impl EventEmitter<PageEvent> for FeedView {}
impl EventEmitter<FeedEvent> for FeedView {}

impl FeedView {
    // `header` scrolls along, above everything else.
    pub fn new(kind: Kind, header: Option<AnyView>, cx: &mut Context<Self>) -> Self {
        let list = ListState::new(ABOVE + 1, ListAlignment::Top, px(OVERDRAW));
        let (this, stand) = (cx.weak_entity(), Stand::default());
        let scrolled = stand.clone();
        list.set_scroll_handler(move |event: &ListScrollEvent, _, cx| {
            scrolled.forget();
            let _ = this.update(cx, |this, cx| {
                if event.visible_range.end + EARLY >= event.count {
                    this.load_more(cx);
                }
                this.rest_unseen(&event.visible_range, cx);
            });
        });
        Self {
            backend: cx.global::<Backend>().clone(),
            kind,
            header,
            chips: Vec::new(),
            chosen: 0,
            chip_scroll: ScrollHandle::new(),
            orders: Vec::new(),
            first_page: None,
            sieve: None,
            items: Sifted::default(),
            lines: Vec::new(),
            width: px(0.0),
            grid: Grid::default(),
            is_large: false,
            stand,
            list,
            next: None,
            empty_pages: 0,
            state: State::Loading,
            load: None,
            _subscriptions: [cx.observe_global::<Tools>(Self::follow_tools), Tools::redraw_with_brandings(cx)],
        }
    }

    // Leaves out what the person doesn't want to see there.
    pub fn at(mut self, spot: Spot, cx: &App) -> Self {
        let mut sieve = Sieve::new(spot);
        sieve.renew(cx.global::<Tools>().tidy());
        self.sieve = Some(sieve);
        self
    }

    fn follow_tools(&mut self, cx: &mut Context<Self>) {
        let tidy = cx.global::<Tools>().tidy();
        if !self.sieve.as_mut().is_some_and(|sieve| sieve.renew(tidy)) {
            return;
        }
        let sieve = self.sieve.as_ref();
        for item in self.items.all_mut() {
            if let Item::Shorts(shelf) = item {
                shelf.sift(sieve);
            }
        }
        self.items.sift(hides(sieve));
        self.lines.clear();
        self.stand.forget();
        self.list.reset(ABOVE + 1);
        self.arrange();
        // What was hidden can show now, and the other way round. What YouTube itself had to say stays.
        let is_hidden = matches!(self.state, State::Empty(_)) && self.items.count() > 0;
        if is_hidden || matches!(self.state, State::Shown | State::Paused) {
            self.empty_pages = 0;
            self.state = match self.items.is_empty() && self.next.is_none() {
                true => State::Empty(self.nothing()),
                false => State::Shown,
            };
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

    fn nothing(&self) -> SharedString {
        if self.kind == Kind::Search { text::common::NOTHING_FOUND } else { text::common::NOTHING_HERE_SHORT }
            .get()
            .into()
    }

    pub fn set(&mut self, feed: Feed, cx: &mut Context<Self>) {
        self.chosen = feed.chips.iter().position(|chip| chip.is_selected).unwrap_or(0);
        self.chips =
            feed.chips.iter().map(|chip| Chip { name: chip.name.clone().into(), token: chip.token.clone() }).collect();
        self.orders = if feed.orders.len() > 1 { feed.orders.clone() } else { Vec::new() };
        self.first_page = feed.chips.iter().any(|chip| chip.token.is_none()).then(|| feed.clone());
        self.list.remeasure_items(1..ABOVE);
        self.refill(feed, cx);
    }

    // What is below the chips, for example in another order.
    pub fn refill(&mut self, feed: Feed, cx: &mut Context<Self>) {
        self.clear();
        self.add(feed, cx);
    }

    // For a page that is on its way.
    pub fn wait(&mut self, cx: &mut Context<Self>) {
        self.clear();
        cx.notify();
    }

    pub fn fail(&mut self, cx: &mut Context<Self>) {
        self.clear();
        self.state = State::Failed;
        cx.notify();
    }

    pub fn trailers(&self) -> impl Iterator<Item = &Entity<Trailer>> {
        self.items.iter().filter_map(|item| if let Item::Trailer(trailer, _) = item { Some(trailer) } else { None })
    }

    // It's always among the first items.
    fn rest_unseen(&self, seen: &Range<usize>, cx: &mut Context<Self>) {
        let first = self.lines.iter().zip(ABOVE..).take(ABOVE + 1);
        for (line, _) in first.filter(|(_, place)| !seen.contains(place)) {
            if let Some([Item::Trailer(trailer, _)]) = self.items.get(line.clone()) {
                trailer.update(cx, Trailer::end);
            }
        }
    }

    pub fn go_up(&self) {
        self.stand.forget();
        self.list.scroll_to(ListOffset::default());
    }

    // How far the header has gone up, or nothing once it's out of sight.
    pub fn scrolled(&self) -> Option<Pixels> {
        let top = self.list.logical_scroll_top();
        (top.item_ix == 0).then_some(top.offset_in_item)
    }

    // For a page with several lists below one header.
    pub fn scroll_header(&self, offset: Pixels) {
        self.stand.forget();
        self.list.scroll_to(ListOffset { item_ix: 0, offset_in_item: offset });
    }

    pub fn header_changed(&self) {
        self.list.remeasure_items(0..1);
    }

    fn clear(&mut self) {
        let was_below = self.list.logical_scroll_top().item_ix >= ABOVE;
        self.stand.forget();
        self.items.clear();
        let old = take(&mut self.lines).len();
        self.list.splice(ABOVE..ABOVE + old, 0);
        self.list.remeasure_items(ABOVE..ABOVE + 1);
        // The chips stay where they are, or at the top if they were scrolled away.
        if was_below {
            self.list.scroll_to(ListOffset { item_ix: 1, offset_in_item: px(0.0) });
        }
        self.next = None;
        self.empty_pages = 0;
        self.state = State::Loading;
        self.load = None;
    }

    fn add(&mut self, mut feed: Feed, cx: &mut Context<Self>) {
        let (old, message) = (self.items.len(), feed.message.take());
        let is_blank = feed.sections.is_empty();
        for section in take(&mut feed.sections) {
            self.add_section(section, cx);
        }
        self.arrange();
        self.empty_pages = if self.items.len() == old { self.empty_pages + 1 } else { 0 };
        let is_too_empty = self.empty_pages >= MAX_EMPTY_PAGES;
        self.next = feed.next.filter(|_| !(is_blank && is_too_empty));
        self.state = match message {
            _ if is_too_empty && self.next.is_some() => State::Paused,
            _ if !self.items.is_empty() || self.next.is_some() => State::Shown,
            Some(message) => State::Empty(message.title.into()),
            None => State::Empty(self.nothing()),
        };
        self.list.remeasure_items(ABOVE + self.lines.len()..ABOVE + self.lines.len() + 1);
        self.fill(cx);
        cx.notify();
    }

    fn add_section(&mut self, section: Section, cx: &mut Context<Self>) {
        let is_shorts = !section.cards.is_empty() && section.cards.iter().all(|card| matches!(card, Card::Short(_)));
        let title = section.title.map(SharedString::from);
        if is_shorts && section.layout != Layout::Grid {
            let shorts = section.cards.into_iter().filter_map(|card| match card {
                Card::Short(short) => Some(Rc::new(short.into())),
                _ => None,
            });
            let title = title.unwrap_or_else(|| word(Word::Shorts, cx));
            return self.keep([Item::Shorts(Shelf::new(title, shorts.collect(), self.sieve.as_ref()))]);
        }
        let is_shelf = section.layout == Layout::Shelf && self.kind == Kind::Small;
        let mut items = Vec::with_capacity(section.cards.len());
        let mut shorts = Vec::new();
        for card in section.cards {
            items.push(match card {
                Card::Short(short) if is_shorts => Item::Short(Rc::new(short.into())),
                Card::Short(short) => {
                    shorts.push(Rc::new(short.into()));
                    continue;
                }
                Card::Video(video) => Item::Video(Rc::new(video.into())),
                Card::Playlist(playlist) => {
                    let id = playlist.id.clone();
                    let video = Rc::new(Video::from(playlist));
                    let open = opening(&video, id);
                    Item::Playlist(video, open)
                }
                Card::Channel(channel) => Item::Channel(ChannelCard::new(channel, cx)),
                Card::Post(post) => {
                    let post = cx.new(|cx| PostCard::new(*post, false, cx));
                    let subscriptions = [
                        cx.subscribe(&post, |_, _, event: &PageEvent, cx| cx.emit(event.clone())),
                        cx.observe(&post, |this, post, cx| this.remeasure_post(&post, cx)),
                    ];
                    Item::Post(post, subscriptions)
                }
                Card::Trailer(trailer) => {
                    let trailer = cx.new(|cx| Trailer::new(*trailer, cx));
                    let events = cx.subscribe(&trailer, |_, _, event: &PageEvent, cx| cx.emit(event.clone()));
                    Item::Trailer(trailer, events)
                }
                Card::Game(_) => continue,
            });
        }
        // A list can go on on the next page, with its title once more.
        let is_known =
            |known: &Item| matches!(known, Item::Heading { title: known, .. } if Some(known) == title.as_ref());
        let goes_on = self.items.iter().rev().find(|item| matches!(item, Item::Heading { .. })).is_some_and(is_known);
        if let Some(title) = title.filter(|_| !goes_on && !(items.is_empty() && shorts.is_empty())) {
            let more = section.more.map(|more| (more.label.into(), more.page.into()));
            self.keep([Item::Heading { title, subtitle: section.subtitle.map(Into::into), more }]);
        }
        let is_plain = |item: &Item| matches!(item, Item::Video(_) | Item::Playlist(..));
        if is_shelf && !items.is_empty() && items.iter().all(is_plain) {
            let cards = items.into_iter().filter_map(|item| match item {
                Item::Video(video) => Some((video.clone(), PageEvent::Open(video))),
                Item::Playlist(video, open) => Some((video, open)),
                _ => None,
            });
            let cards = cards.collect();
            self.keep([Item::Shelf { cards, scroll: ScrollHandle::new() }]);
        } else {
            self.keep(items);
        }
        if !shorts.is_empty() {
            self.keep([Item::Shorts(Shelf::new(word(Word::Shorts, cx), shorts, self.sieve.as_ref()))]);
        }
    }

    fn keep(&mut self, items: impl IntoIterator<Item = Item>) {
        self.items.extend(items, hides(self.sieve.as_ref()));
    }

    // The last line can get more videos, and those before it stay as they are.
    fn arrange(&mut self) {
        let old = self.lines.len();
        let mut from = self.lines.pop().map_or(0, |line| line.start);
        let kept = self.lines.len();
        while let Some(first) = self.items.get(from) {
            let count = match first {
                Item::Video(_) | Item::Playlist(..) => {
                    let is_video = |item: &&Item| matches!(item, Item::Video(_) | Item::Playlist(..));
                    self.items[from..].iter().take(self.grid.columns).take_while(is_video).count()
                }
                Item::Short(_) => {
                    let is_short = |item: &&Item| matches!(item, Item::Short(_));
                    self.items[from..].iter().take(self.shorts_in_line()).take_while(is_short).count()
                }
                _ => 1,
            };
            self.lines.push(from..from + count);
            from += count;
        }
        self.list.splice(ABOVE + kept..ABOVE + old, self.lines.len() - kept);
    }

    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a screen has few columns")]
    fn shorts_in_line(&self) -> usize {
        if self.is_large { (f32::from(self.width) / SHORT).round() as usize } else { SHORTS * self.grid.columns }
    }

    fn follow_width(&mut self, width: f32, is_large: bool) {
        let grid = if self.kind == Kind::Small { Grid::rows(width) } else { Grid::cards(width, is_large) };
        if self.width == px(width) && self.is_large == is_large {
            return;
        }
        let shorts = self.shorts_in_line();
        self.width = px(width);
        self.stand.note(&self.list, &self.lines, ABOVE);
        self.is_large = is_large;
        let had = replace(&mut self.grid, grid);
        if had.columns != grid.columns || shorts != self.shorts_in_line() {
            self.lines.clear();
            self.list.reset(ABOVE + 1);
            self.arrange();
        }
        self.stand.find(&self.list, &self.lines, ABOVE);
    }

    fn load_more(&mut self, cx: &mut Context<Self>) {
        if self.load.is_some() || self.state != State::Shown {
            return;
        }
        let Some(token) = self.next.clone() else { return };
        self.fetch(token, State::MoreFailed, cx);
    }

    fn fetch(&mut self, token: String, failure: State, cx: &mut Context<Self>) {
        let (youtube, kind) = (self.backend.youtube.clone(), self.kind);
        let feed = self.backend.run(async move {
            match kind {
                Kind::Search => youtube.more_results(&token).await.map(feed_of),
                Kind::Wide | Kind::Small => youtube.more_feed(&token).await,
            }
        });
        self.load = Some(cx.spawn(async move |this, cx| {
            let feed = feed.await;
            let _ = this.update(cx, |this, cx| {
                this.load = None;
                match feed {
                    Ok(feed) => this.add(feed, cx),
                    Err(error) => {
                        log::log!(unless_offline(&error, Level::Warn), "a list didn't load: {error:#}");
                        this.state = failure;
                        this.list.remeasure_items(ABOVE + this.lines.len()..ABOVE + this.lines.len() + 1);
                    }
                }
                cx.notify();
            });
        }));
    }

    fn choose(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(chip) = self.chips.get(index) else { return };
        self.chosen = index;
        match (chip.token.clone(), self.first_page.clone()) {
            (Some(token), _) => {
                self.clear();
                self.fetch(token, State::Failed, cx);
            }
            (None, Some(feed)) => self.refill(feed, cx),
            (None, None) => {}
        }
        cx.notify();
    }

    fn offer_orders(&self, cx: &mut Context<Self>) {
        let entries = self.orders.iter().enumerate().map(|(index, order)| {
            let this = cx.weak_entity();
            let act = move |_: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |this, cx| this.sort(index, cx));
            };
            Entry::choice(order.name.clone(), order.is_selected, Rc::new(act))
        });
        let menu = Menu { title: Some(word(Word::SortBy, cx)), entries: entries.collect(), ..Menu::default() };
        cx.emit(PageEvent::Menu(menu));
    }

    fn sort(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(chosen) = self.orders.get(index).filter(|order| !order.is_selected) else { return };
        let params = chosen.params.clone();
        for (place, order) in self.orders.iter_mut().enumerate() {
            order.is_selected = place == index;
        }
        self.clear();
        cx.emit(FeedEvent::Reorder(params));
        cx.notify();
    }

    fn try_again(&mut self, cx: &mut Context<Self>) {
        match (&self.state, self.chips.get(self.chosen).and_then(|chip| chip.token.clone())) {
            (State::Failed, Some(token)) => {
                self.clear();
                self.fetch(token, State::Failed, cx);
            }
            (State::Failed, None) => {
                self.clear();
                cx.emit(FeedEvent::Retry);
            }
            _ => {
                self.empty_pages = 0;
                self.state = State::Shown;
                self.load_more(cx);
            }
        }
        cx.notify();
    }

    fn render_bar(&self, theme: &Theme, cx: &Context<Self>) -> AnyElement {
        if self.chips.len() > 1 {
            let this = cx.weak_entity();
            let names = self.chips.iter().map(|chip| chip.name.clone());
            return chips(names, self.chosen, &self.chip_scroll, theme, move |index, _, cx| {
                let _ = this.update(cx, |this, cx| this.choose(index, cx));
            })
            .into_any_element();
        }
        let Some(order) = self.orders.iter().find(|order| order.is_selected).or(self.orders.first()) else {
            return div().into_any_element();
        };
        let button = div()
            .id("sort")
            .role(Role::Button)
            .aria_label(word(Word::SortBy, cx))
            .tall(36.0)
            .px(px(SIDE))
            .flex()
            .items_center()
            .gap_2()
            .rounded_full()
            .lights_up(theme)
            .text_size(px(14.0))
            .font_weight(FontWeight::MEDIUM)
            .child(Icon::Sort.view(20.0, theme.text))
            .child(SharedString::from(&order.name))
            .on_click(cx.listener(|this, _, _, cx| this.offer_orders(cx)));
        div().tall(HEADING).flex().items_center().child(button).into_any_element()
    }

    fn render_line(&self, line: usize, width: f32, cx: &Context<Self>) -> AnyElement {
        let theme = cx.global::<Theme>();
        let Some(range) = self.lines.get(line).cloned() else { return self.render_end(width, theme, cx) };
        let first = range.start;
        let Some(items) = self.items.get(range) else { return div().into_any_element() };
        match items {
            [Item::Heading { title, subtitle, more }] => {
                render_heading(line, title, subtitle.as_ref(), more.as_ref(), theme, cx).into_any_element()
            }
            [Item::Shorts(shelf)] => {
                let open = |video: &Rc<Video>| PageEvent::Open(video.clone());
                let offer = |video: &Rc<Video>| PageEvent::Offer(video.clone());
                let (side, columns) = (self.grid.side, self.grid.columns);
                let shelf = shelf.view(line, columns, width - 2.0 * side, passes(open, cx), passes(offer, cx), cx);
                div().w_full().px(px(side)).child(shelf).into_any_element()
            }
            [Item::Shelf { cards, scroll }] => {
                let cards = cards.iter().enumerate();
                let cards =
                    cards.map(|(index, (video, open))| small_card(index, video, theme, emits(open.clone(), cx), cx));
                div()
                    .id(("shelf", line))
                    .w_full()
                    .px(px(SIDE))
                    .pb(px(SHELF_BELOW))
                    .flex()
                    .gap(px(SIDE))
                    .overflow_x_scroll()
                    .restrict_scroll_to_axis()
                    .track_scroll(scroll)
                    .children(cards)
                    .into_any_element()
            }
            [Item::Channel(channel)] => {
                let channel = channel.view(line, theme).on_click(opens_channel(&channel.id, cx));
                channel.when(self.is_large, |channel| channel.max_w(px(ROWS))).into_any_element()
            }
            [Item::Post(post, _)] if self.is_large => in_the_middle(post.clone(), &Grid::cards(width, true)),
            [Item::Post(post, _)] => post.clone().into_any_element(),
            [Item::Trailer(trailer, _)] => trailer.clone().into_any_element(),
            [Item::Short(_), ..] => {
                #[expect(clippy::cast_precision_loss, reason = "a screen has few columns")]
                let count = self.shorts_in_line() as f32;
                let card = (width - SHORTS_GAP * (count - 1.0)) / count;
                let shorts = items.iter().enumerate().filter_map(|(place, item)| {
                    let Item::Short(short) = item else { return None };
                    let open = emits(PageEvent::Open(short.clone()), cx);
                    let offer = emits(PageEvent::Offer(short.clone()), cx);
                    Some(short_card(place, short, card, Corners::default(), open, offer, cx))
                });
                let shorts = div().w_full().pb(px(SHORTS_GAP)).flex().gap(px(SHORTS_GAP)).children(shorts);
                shorts.into_any_element()
            }
            videos => {
                let width = self.grid.cell(width);
                let videos = videos.iter().enumerate().filter_map(|(column, item)| {
                    let (video, open) = match item {
                        Item::Video(video) => (video, PageEvent::Open(video.clone())),
                        Item::Playlist(video, open) => (video, open.clone()),
                        _ => return None,
                    };
                    let index = first + column;
                    let is_video = matches!(item, Item::Video(_));
                    let row = if self.kind == Kind::Small {
                        let offer = is_video.then(|| emits(PageEvent::Offer(video.clone()), cx));
                        small_row(index, video, theme, emits(open, cx), offer, cx).into_any_element()
                    } else {
                        let offer = PageEvent::Offer(video.clone());
                        let channel = video.channel_id.as_ref().map(|id| opens_channel(id, cx));
                        let row = video_row(
                            index,
                            video,
                            (width, self.grid.radius),
                            emits(open, cx),
                            emits(offer, cx),
                            channel,
                            cx,
                        );
                        row.into_any_element()
                    };
                    Some(div().flex_none().w(px(width)).child(row))
                });
                self.grid.line().children(videos).into_any_element()
            }
        }
    }

    // A poll grows once somebody has voted.
    fn remeasure_post(&self, post: &Entity<PostCard>, cx: &mut Context<Self>) {
        let is_it = |item: &Item| matches!(item, Item::Post(known, _) if known == post);
        let place = self.items.iter().position(is_it);
        let line = place.and_then(|place| self.lines.iter().position(|line| line.contains(&place)));
        if let Some(line) = line {
            self.list.remeasure_items(ABOVE + line..ABOVE + line + 1);
        }
        cx.notify();
    }

    fn render_waiting(&self, count: usize, width: f32, theme: &Theme) -> impl Iterator<Item = AnyElement> + use<> {
        let is_small = self.kind == Kind::Small;
        let (theme, grid) = (theme.clone(), self.grid);
        (0..count).map(move |_| {
            let width = grid.cell(width);
            if is_small {
                waiting_small_row(&theme).into_any_element()
            } else if grid.is_large() {
                let all = (0..grid.columns).map(|_| div().flex_none().w(px(width)).child(waiting_row(width, &theme)));
                grid.line().children(all).into_any_element()
            } else {
                waiting_row(width, &theme).into_any_element()
            }
        })
    }

    fn render_end(&self, width: f32, theme: &Theme, cx: &Context<Self>) -> AnyElement {
        let end = div().w_full().pb(px(LAST_SPACE));
        let asks = |text: &'static str, id: &'static str, label: &'static str| {
            let button = wide_button(id, label, theme).on_click(cx.listener(|this, _, _, cx| this.try_again(cx)));
            render_words(text.into()).child(button)
        };
        match &self.state {
            State::Loading => {
                let count = if self.kind == Kind::Small { 6 } else { 3 };
                end.children(self.render_waiting(count, width, theme)).into_any_element()
            }
            State::Shown if self.next.is_some() => {
                end.children(self.render_waiting(1, width, theme)).into_any_element()
            }
            State::Shown => end.into_any_element(),
            State::Empty(text) => end.child(render_words(text.clone())).into_any_element(),
            State::Failed | State::MoreFailed => end
                .child(asks(text::common::NOT_LOADED.get(), "try-again", text::common::TRY_AGAIN.get()))
                .into_any_element(),
            State::Paused => end
                .child(asks(text::common::NOTHING_NEW.get(), "go-on", text::lists::LOAD_MORE.get()))
                .into_any_element(),
        }
    }
}

fn hides(sieve: Option<&Sieve>) -> Option<impl Fn(&Item) -> bool> {
    sieve.filter(|sieve| !sieve.is_open()).map(|sieve| {
        move |item: &Item| match item {
            // A list of nothing but Shorts was opened to see them.
            Item::Short(video) => sieve.hides_listed(&video.listed()),
            Item::Video(video) | Item::Playlist(video, _) => {
                (sieve.hides_shorts() && video.short.is_some()) || sieve.hides_listed(&video.listed())
            }
            Item::Shorts(shelf) => sieve.hides_shorts() || shelf.shorts.is_empty(),
            Item::Shelf { .. } => sieve.hides_shelves(),
            Item::Post(..) => sieve.hides_posts(),
            Item::Trailer(..) => sieve.hides_trailer(),
            Item::Heading { .. } | Item::Channel(_) => false,
        }
    })
}

// With what goes on, which YouTube's own type for it leaves out.
pub fn feed_of(mut results: SearchResults) -> Feed {
    let next = results.next.take();
    Feed { next, ..results.into() }
}

// A mix has no page, so it begins to play.
fn opening(video: &Rc<Video>, id: String) -> PageEvent {
    if is_mix(&id) && !video.id.is_empty() {
        let playlist = Some(Rc::new(InPlaylist::new(id)));
        return PageEvent::Open(Rc::new(Video { playlist, ..Video::clone(video) }));
    }
    PageEvent::Go(Destination::Playlist(id))
}

fn passes(
    event: fn(&Rc<Video>) -> PageEvent,
    cx: &Context<FeedView>,
) -> impl Fn(&Rc<Video>, &mut Window, &mut App) + use<> {
    let this = cx.weak_entity();
    move |video, _, cx| {
        let _ = this.update(cx, |_, cx| cx.emit(event(video)));
    }
}

fn opens_channel(id: &SharedString, cx: &Context<FeedView>) -> impl Fn(&ClickEvent, &mut Window, &mut App) + use<> {
    let (this, id) = (cx.weak_entity(), id.clone());
    move |_, _, cx| {
        let _ = this.update(cx, |_, cx| cx.emit(PageEvent::Go(Destination::channel(id.to_string()))));
    }
}

fn render_words(text: SharedString) -> Div {
    div()
        .w_full()
        .px_8()
        .py(px(48.0))
        .flex()
        .flex_col()
        .items_center()
        .gap_4()
        .text_center()
        .line_height(px(22.0))
        .child(div().w_full().text_size(px(16.0)).font_weight(FontWeight::MEDIUM).child(text))
}

fn render_heading(
    line: usize,
    title: &SharedString,
    subtitle: Option<&SharedString>,
    more: Option<&(SharedString, Destination)>,
    theme: &Theme,
    cx: &Context<FeedView>,
) -> impl IntoElement + use<> {
    let more = more.map(|(label, page)| {
        div()
            .id("view-all")
            .role(Role::Button)
            .aria_label(label.clone())
            .flex_none()
            .tall(36.0)
            .px_3()
            .flex()
            .items_center()
            .rounded_full()
            .lights_up(theme)
            .text_size(px(14.0))
            .font_weight(FontWeight::MEDIUM)
            .text_color(theme.link)
            .on_click(emits(PageEvent::Go(page.clone()), cx))
            .child(label.clone())
    });
    let words = div()
        .flex_1()
        .min_w_0()
        .child(div().truncate().text_size(px(18.0)).font_weight(FontWeight::BOLD).child(title.clone()))
        .children(subtitle.map(|subtitle| {
            div().truncate().text_size(px(12.0)).text_color(theme.text_secondary).child(subtitle.clone())
        }));
    div().id(("heading", line)).min_h(px(HEADING)).pl(px(SIDE)).flex().items_center().child(words).children(more)
}

impl Render for FeedView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let width = page_width(window);
        self.follow_width(width, is_large(window));
        let lines = cx.processor(move |this, index: usize, _, cx| match index {
            0 => div().w_full().children(this.header.clone()).into_any_element(),
            1 => this.render_bar(cx.global::<Theme>(), cx),
            _ => this.render_line(index - ABOVE, width, cx),
        });
        list(self.list.clone(), lines).size_full().pb(bar_height(window))
    }
}
