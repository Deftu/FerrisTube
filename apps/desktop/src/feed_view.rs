use std::collections::{HashMap, HashSet};
use std::iter;
use std::mem::take;

use ferristube_backend::{Word, word};
use ferristube_innertube::{Card, CardSize, Chip, Feed, FeedOrder, FeedbackToken, Layout, Section};
use gpui::prelude::*;
use gpui::{
    AnyElement, AnyView, App, ClickEvent, Context, Div, Entity, EventEmitter, FocusHandle, FontWeight, KeyDownEvent,
    ListAlignment, ListOffset, ListState, Pixels, SharedString, Stateful, Subscription, Task, TextSpot, Window, div,
    list, px,
};
use log::Level;

use crate::autoscroll::Scroller;
use crate::backend::{Backend, unless_offline};
use crate::browser::open_in_browser;
use crate::buttons::{BUTTON_ICON, chip_colors, pill, plain};
use crate::card_hover::TrailerPlayer;
use crate::card_list::{CardList, Sieve, Spot, reveal_row};
use crate::card_margin::{HOVER_MARGIN, Margin};
use crate::cards::{
    CardView, STACK_HEIGHT, VIDEO_ASPECT, VideoCard, all_hidden, failure, mixed_card, notice, pause, row_card, spinner,
};
use crate::context_menu::Action;
use crate::downloads_page::go_button;
use crate::extensions::Extensions;
use crate::feed_row::{feed_row, remove_button};
use crate::feel::PerRow;
use crate::find::{Findable, More, Texts, tell_card};
use crate::fonts::Headline;
use crate::form::{focusable, reachable};
use crate::guide::page_width;
use crate::icons::Icon;
use crate::motion::Entrance;
use crate::navigation::{PageEvent, Place};
use crate::page_menu::{MenuEntry, PageMenu};
use crate::placeholder::{GridOf, GridShape, chips, grid, rows as placeholder_rows};
use crate::post_card::{POST_GAP, POST_WIDTH, TILE_HEIGHT, TILE_WIDTH, post_card};
use crate::queue::Queued;
use crate::settings::Settings;
use crate::small_card::{BOX_HEIGHT, SMALL_CARD, small_card};
use crate::strip::Strip;
use crate::theme::Theme;
use crate::trailer_card::trailer_card;

pub const MARGIN: f32 = 24.0;
const GAP: f32 = 16.0;
const LINE_GAP: f32 = 40.0;
const TRAILER_GAP: f32 = 36.0;
// The website keeps the room of a box that only the channel itself sees.
const ABOVE_POSTS: f32 = 72.0;
const SECTION_GAP: f32 = 32.0;
const END_HEIGHT: f32 = 104.0;
const MIN_CARD: f32 = 320.0;
const MIN_COMPACT: f32 = 240.0;
const MIN_SHORT: f32 = 200.0;
const FIXED_GAP: f32 = 8.0;
const DENSE_GAP: f32 = 4.0;
const MAX_SUBTITLE: f32 = 624.0;
// Below the button that sorts a list.
const BELOW_ORDER: f32 = 8.0;
// Around the button that unfolds a section.
const FOLD_GAP: f32 = 14.0;
const FOLD_WIDTH: f32 = 360.0;
const FOLDED_TOP: f32 = 30.0;
const LINE_ABOVE: f32 = 28.0;
const LINE_BELOW: f32 = 33.0;
// Above and below a folded section's title, when it has a button beside it.
const BESIDE_MORE: f32 = 7.0;
const DENSE_TOP: f32 = 21.0;
const MAX_LIST_WIDTH: f32 = 1096.0;
const PICTURE_SHARE: f32 = 0.4;
const MIN_PICTURE: f32 = 240.0;
const MAX_PICTURE: f32 = 360.0;
const CHIPS_HEIGHT: f32 = 56.0;
const CHIP_HEIGHT: f32 = 32.0;
const ARROW: f32 = 40.0;
const OVERDRAW: f32 = 400.0;
const LOAD_AHEAD: usize = 4;
// YouTube can send page after page with nothing this app shows.
const MAX_EMPTY_PAGES: usize = 3;

// Of what is above all rows.
pub const HEAD_SPOT: TextSpot = TextSpot { part: "feed-head", row: 0 };
const TITLE: &str = "feed-title";
const CARD: &str = "feed-card";

// Shows a feed's chips and sections, and loads more of it while scrolling.
pub struct FeedView {
    backend: Backend,
    header: Option<AnyView>,
    chips: Vec<ChipView>,
    chip_strip: Strip,
    orders: Vec<FeedOrder>,
    order_menu: Entity<PageMenu>,
    // The feed as it came, for the chip that has no token because it was already open.
    first_page: Option<Feed>,
    sections: Vec<SectionView>,
    message: Option<(SharedString, Option<SharedString>)>,
    status: Status,
    next: Option<String>,
    empty_pages: usize,
    load: Option<Task<()>>,
    rows: Vec<Row>,
    list: ListState,
    columns: Columns,
    // Only for feeds that leave out what the user hides.
    sieve: Option<Sieve>,
    // Shows a grid of videos as a list.
    is_list: bool,
    placeholder: Placeholder,
    // Of what is below the header, which another tab or chip leaves in place.
    entrance: Entrance,
    // How far that has come in this frame.
    shown: f32,
    // Whether people choose how many videos are in a row.
    has_per_row: bool,
    // Whether everyone can see all of its videos.
    is_public: bool,
    // On the left and on the right.
    margin: fn(&Window, &App) -> f32,
    // The width that something beside the list takes.
    side: f32,
    // Where to find a page with nothing that this app shows.
    outside: Option<Outside>,
    // Shows nothing until YouTube has said whether that is so.
    is_emptied: bool,
    // By section and video.
    removed: HashSet<(usize, SharedString)>,
    // Plays the video at the top of a channel's page.
    trailer: Option<Entity<TrailerPlayer>>,
    // What the keys were on in the last frame.
    focused: Option<FocusHandle>,
    focused_row: Option<usize>,
    _subscriptions: [Subscription; 2],
}

// Someone asked for another try at the page that `FeedView::fail` was about.
pub struct Retry;

// Someone wants the feed in another order. The params are for the page that it's on.
pub struct Reorder(pub String);

// What a feed usually turns out to be, for while it loads.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Placeholder {
    Grid(GridOf),
    GridWithChips,
    List,
}

#[derive(Clone)]
pub struct Outside {
    pub title: SharedString,
    pub text: SharedString,
    pub url: SharedString,
}

// The person wants a video gone. The list shows it so already.
#[derive(Clone)]
pub struct Removal {
    pub token: FeedbackToken,
    section: usize,
    video_id: SharedString,
}

#[derive(Clone, Default, PartialEq, Eq)]
enum Status {
    #[default]
    Ready,
    Loading,
    // With the chip's token if that is what didn't load.
    Failed(Option<String>),
    MoreFailed,
    // Until the user asks for more.
    Paused,
}

struct ChipView {
    name: SharedString,
    token: Option<String>,
    is_selected: bool,
    is_first_page: bool,
}

struct SectionView {
    title: Option<SharedString>,
    subtitle: Option<SharedString>,
    more: Option<(SharedString, Place)>,
    play: Option<(SharedString, PageEvent)>,
    layout: Layout,
    size: CardSize,
    is_unfolded: bool,
    cards: CardList,
    is_shorts: bool,
    // Between the videos of a feed. Shorts have a switch of their own.
    is_shelf: bool,
    strip: Strip,
    // For the videos that can be taken out.
    removals: HashMap<SharedString, FeedbackToken>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Columns {
    cards: usize,
    compact: usize,
    shorts: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Row {
    Header,
    Chips,
    Order,
    // Takes the place of the sections while there are none.
    Status,
    Title(usize),
    // `borrowed` cards from the grid after the next shelf fill the line up.
    Line { section: usize, first: usize, count: usize, borrowed: usize },
    Shelf { section: usize, count: usize },
    // Shows the rest of the section, or hides it again.
    Fold { section: usize, is_unfolded: bool },
    Item { section: usize, index: usize },
    // Shows whether more is on its way.
    End,
}

impl EventEmitter<PageEvent> for FeedView {}
impl EventEmitter<Retry> for FeedView {}
impl EventEmitter<Reorder> for FeedView {}
impl EventEmitter<Removal> for FeedView {}

impl FeedView {
    // `header` scrolls along, above everything else.
    pub fn new(header: Option<AnyView>, cx: &mut Context<Self>) -> Self {
        Self {
            backend: cx.global::<Backend>().clone(),
            header,
            chips: Vec::new(),
            chip_strip: Strip::default(),
            orders: Vec::new(),
            order_menu: cx.new(PageMenu::new),
            first_page: None,
            sections: Vec::new(),
            message: None,
            status: Status::Loading,
            next: None,
            empty_pages: 0,
            load: None,
            rows: Vec::new(),
            list: ListState::new(0, ListAlignment::Top, px(OVERDRAW)),
            columns: Columns { cards: 1, compact: 1, shorts: 1 },
            sieve: None,
            is_list: false,
            placeholder: Placeholder::Grid(GridOf::Videos),
            entrance: Entrance::default(),
            shown: 1.0,
            has_per_row: false,
            is_public: false,
            margin: |_, _| MARGIN,
            side: 0.0,
            outside: None,
            is_emptied: false,
            removed: HashSet::new(),
            trailer: None,
            focused: None,
            focused_row: None,
            _subscriptions: [
                Extensions::redraw_with_brandings(cx),
                cx.observe_global::<Extensions>(|_, cx| cx.notify()),
            ],
        }
    }

    pub fn with_hiding(mut self, spot: Spot) -> Self {
        self.sieve = Some(Sieve::new(spot));
        self
    }

    pub fn with_margin(mut self, margin: fn(&Window, &App) -> f32) -> Self {
        self.margin = margin;
        self
    }

    pub fn with_per_row(mut self) -> Self {
        self.has_per_row = true;
        self
    }

    pub fn with_public_videos(mut self) -> Self {
        self.is_public = true;
        self
    }

    pub fn with_outside(mut self, outside: Outside) -> Self {
        self.outside = Some(outside);
        self
    }

    pub fn with_placeholder(mut self, placeholder: Placeholder) -> Self {
        self.placeholder = placeholder;
        self
    }

    pub fn with_list(mut self, is_list: bool) -> Self {
        self.is_list = is_list;
        self
    }

    pub fn set_list(&mut self, is_list: bool, cx: &mut Context<Self>) {
        let place = self.top_place();
        let offset = self.list.logical_scroll_top().offset_in_item;
        self.is_list = is_list;
        self.rows.clear();
        self.list.reset(0);
        self.lay_out();
        self.scroll_to_place(place, offset);
        cx.notify();
    }

    pub fn set_side(&mut self, side: f32) {
        self.side = side;
    }

    pub fn set_emptied(&mut self, is_emptied: bool, cx: &mut Context<Self>) {
        self.is_emptied = is_emptied;
        self.lay_out();
        cx.notify();
    }

    pub fn put_back(&mut self, removal: &Removal, cx: &mut Context<Self>) {
        if self.removed.remove(&(removal.section, removal.video_id.clone())) {
            self.lay_out();
            cx.notify();
        }
    }

    // Replaces everything and goes back to the top. `None` shows that it's loading.
    pub fn set(&mut self, feed: Option<Feed>, cx: &mut Context<Self>) {
        self.chips.clear();
        self.orders.clear();
        self.chip_strip.reset();
        self.load = None;
        self.clear(if feed.is_some() { Status::Ready } else { Status::Loading });
        self.list.scroll_to(ListOffset::default());
        self.first_page = feed.clone().filter(|feed| feed.chips.iter().any(is_first_page));
        if let Some(feed) = feed {
            self.add(feed, cx);
        }
        cx.notify();
    }

    // What is below the header, in the order that was asked for.
    pub fn refill(&mut self, feed: Feed, cx: &mut Context<Self>) {
        self.clear_below_chips();
        self.add(feed, cx);
        cx.notify();
    }

    fn sort(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(chosen) = self.orders.get(index).filter(|order| !order.is_selected) else { return };
        let params = chosen.params.clone();
        for (place, order) in self.orders.iter_mut().enumerate() {
            order.is_selected = place == index;
        }
        self.load = None;
        self.clear_below_chips();
        cx.emit(Reorder(params));
        cx.notify();
    }

    fn open_order_menu(&mut self, event: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        let entries = self.orders.iter().enumerate().map(|(index, order)| {
            let this = cx.weak_entity();
            MenuEntry::choice(order.name.clone(), order.is_selected, move |_, cx| {
                let _ = this.update(cx, |this, cx| this.sort(index, cx));
            })
        });
        let entries = entries.collect();
        self.order_menu.update(cx, |menu, cx| menu.open(event.position(), entries, window, cx));
    }

    // Shows that the page didn't load. Emits `Retry` when asked to try again.
    pub fn fail(&mut self, cx: &mut Context<Self>) {
        self.chips.clear();
        self.orders.clear();
        self.first_page = None;
        self.load = None;
        self.clear(Status::Failed(None));
        cx.notify();
    }

    pub fn has_failed(&self) -> bool {
        matches!(self.status, Status::Failed(None))
    }

    // Whether there is nothing yet, and it isn't known what there will be.
    pub fn is_waiting(&self) -> bool {
        !self.has_cards() && (self.status == Status::Loading || self.load.is_some())
    }

    // Lets everything below the header come in, for when that stays.
    pub fn enter(&mut self) {
        self.entrance = Entrance::now();
    }

    pub fn is_empty(&self) -> bool {
        self.sections.is_empty() && self.status == Status::Ready
    }

    pub fn scroller(&self) -> Option<Scroller> {
        Some(Scroller::List(self.list.clone()))
    }

    fn clear(&mut self, status: Status) {
        self.sections.clear();
        self.trailer = None;
        self.removed.clear();
        self.is_emptied = false;
        self.message = None;
        self.next = None;
        self.empty_pages = 0;
        self.status = status;
        self.lay_out();
    }

    fn add(&mut self, feed: Feed, cx: &mut Context<Self>) {
        self.sift(cx);
        if !feed.chips.is_empty() {
            self.chips = feed.chips.into_iter().map(ChipView::from).collect();
        }
        if feed.orders.len() > 1 {
            self.orders = feed.orders;
        }
        let is_empty = feed.sections.is_empty();
        let count = self.card_count();
        let sieve = self.sieve.as_ref();
        let view = if self.is_public { CardView::public } else { CardView::from };
        for mut section in feed.sections {
            let title = section.title.take().map(SharedString::from);
            let is_more = self
                .sections
                .last()
                .is_some_and(|last| last.layout == section.layout && (title.is_none() || title == last.title));
            if !is_more {
                self.sections.push(SectionView::new(title, &mut section));
            }
            if let Some(last) = self.sections.last_mut() {
                last.removals.extend(section.removals.into_iter().map(|(id, token)| (id.into(), token)));
                let cards = section.cards.into_iter().map(|card| shaped(view(card), section.size));
                last.cards.extend(cards, sieve, last.is_shelf);
                last.find_shape();
            }
        }
        self.message = feed.message.map(|message| (message.title.into(), message.text.map(Into::into)));
        self.empty_pages = if self.card_count() == count { self.empty_pages + 1 } else { 0 };
        let is_too_empty = self.empty_pages >= MAX_EMPTY_PAGES;
        self.next = feed.next.filter(|_| !(is_empty && is_too_empty));
        self.status = if is_too_empty && self.next.is_some() { Status::Paused } else { Status::Ready };
        self.lay_out();
        self.fill(cx);
    }

    // Without a card on the page, nothing else asks for the next one.
    fn fill(&mut self, cx: &Context<Self>) {
        if !self.has_cards() && self.next.is_some() && self.load.is_none() && self.status == Status::Ready {
            self.load_more(cx);
        }
    }

    // Goes through the cards again if the user hides something else now, and returns whether that's so.
    fn sift(&mut self, cx: &App) -> bool {
        if !self.sieve.as_mut().is_some_and(|sieve| sieve.renew(cx.global::<Extensions>().tidy())) {
            return false;
        }
        let place = self.top_place();
        for section in &mut self.sections {
            section.cards.sift(self.sieve.as_ref(), section.is_shelf);
            section.find_shape();
        }
        self.empty_pages = 0;
        if self.status == Status::Paused {
            self.status = Status::Ready;
        }
        let top = self.list.logical_scroll_top();
        self.rows.clear();
        self.list.reset(0);
        self.lay_out();
        self.list.scroll_to(top);
        self.scroll_to_place(place, top.offset_in_item);
        true
    }

    fn has_chips(&self) -> bool {
        !self.chips.is_empty() && !self.sieve.as_ref().is_some_and(Sieve::hides_chips)
    }

    fn has_cards(&self) -> bool {
        self.sections.iter().any(|section| !section.cards.is_empty())
    }

    // Without the hidden ones.
    fn card_count(&self) -> usize {
        self.sections.iter().map(|section| section.cards.len()).sum()
    }

    fn load_more(&mut self, cx: &Context<Self>) {
        let Some(token) = self.next.clone() else { return };
        self.fetch(token, Status::MoreFailed, cx);
    }

    fn open_chip(&mut self, token: String, cx: &mut Context<Self>) {
        for chip in &mut self.chips {
            chip.is_selected = chip.token.as_ref() == Some(&token);
        }
        self.clear_below_chips();
        self.fetch(token.clone(), Status::Failed(Some(token)), cx);
        cx.notify();
    }

    fn open_first_page(&mut self, cx: &mut Context<Self>) {
        let Some(feed) = self.first_page.clone() else { return };
        self.load = None;
        self.clear_below_chips();
        self.add(feed, cx);
        cx.notify();
    }

    fn clear_below_chips(&mut self) {
        // The chips stay where they are, or at the top if they were scrolled away.
        let chips = self.rows.iter().position(|row| matches!(row, Row::Chips | Row::Order)).unwrap_or_default();
        let top = self.list.logical_scroll_top();
        self.clear(Status::Loading);
        self.entrance = Entrance::now();
        self.list.scroll_to(if top.item_ix < chips {
            top
        } else {
            ListOffset { item_ix: chips, ..Default::default() }
        });
    }

    // Any earlier request is dropped.
    fn fetch(&mut self, token: String, failure: Status, cx: &Context<Self>) {
        let youtube = self.backend.youtube.clone();
        let feed = self.backend.run(async move { youtube.more_feed(&token).await });
        self.load = Some(cx.spawn(async move |this, cx| {
            let feed = feed.await;
            let _ = this.update(cx, |this, cx| {
                this.load = None;
                match feed {
                    Ok(feed) => this.add(feed, cx),
                    Err(error) => {
                        log::log!(unless_offline(&error, Level::Error), "the feed didn't load: {error:#}");
                        this.status = failure;
                    }
                }
                cx.notify();
            });
        }));
    }

    fn retry(&mut self, cx: &mut Context<Self>) {
        match take(&mut self.status) {
            Status::Failed(None) => cx.emit(Retry),
            Status::Failed(Some(token)) => self.open_chip(token, cx),
            _ => {
                self.empty_pages = 0;
                self.load_more(cx);
            }
        }
        cx.notify();
    }

    // Keeps the rows that stay the same, so that the page doesn't move.
    fn lay_out(&mut self) {
        let mut rows = take(&mut self.rows);
        let old = rows.clone();
        rows.clear();
        if self.header.is_some() {
            rows.push(Row::Header);
            if self.has_chips() {
                rows.push(Row::Chips);
            }
            if !self.orders.is_empty() {
                rows.push(Row::Order);
            }
        }
        let has_cards = (0..self.sections.len()).any(|section| self.is_visible(section));
        if !has_cards {
            rows.push(Row::Status);
        }
        let mut borrowed = 0;
        for (section, content) in self.sections.iter().enumerate() {
            if !self.is_visible(section) {
                continue;
            }
            if content.title.is_some() {
                rows.push(Row::Title(section));
            }
            let count = content.cards.len();
            match self.layout_of(content) {
                Layout::Grid => {
                    let columns = self.columns.of(content);
                    let starts = (take(&mut borrowed)..count).step_by(columns);
                    rows.extend(starts.map(|first| {
                        let count = columns.min(count - first);
                        borrowed = self.can_lend(section).min(columns - count);
                        Row::Line { section, first, count, borrowed }
                    }));
                }
                Layout::Shelf => rows.push(Row::Shelf { section, count }),
                Layout::Folded => {
                    let columns = self.columns.of(content);
                    let shown = if content.is_unfolded { count } else { count.min(columns) };
                    rows.extend((0..shown).step_by(columns).map(|first| {
                        let count = columns.min(shown - first);
                        Row::Line { section, first, count, borrowed: 0 }
                    }));
                    if count > columns {
                        rows.push(Row::Fold { section, is_unfolded: content.is_unfolded });
                    }
                }
                Layout::List => {
                    let kept = (0..count).filter(|index| !self.is_removed(section, *index));
                    rows.extend(kept.map(|index| Row::Item { section, index }));
                }
            }
        }
        if has_cards {
            rows.push(Row::End);
        }
        // The end shows something else each time, so it's always new.
        let same = iter::zip(&old, &rows).take_while(|(old, new)| old == new && **new != Row::End).count();
        self.list.splice(same..old.len(), rows.len() - same);
        self.rows = rows;
    }

    fn layout_of(&self, section: &SectionView) -> Layout {
        match section.layout {
            Layout::Grid if self.is_list && !section.is_shorts => Layout::List,
            layout => layout,
        }
    }

    fn is_removed(&self, section: usize, index: usize) -> bool {
        if self.removed.is_empty() {
            return false;
        }
        match self.sections.get(section).and_then(|section| section.cards.get(index)) {
            Some(CardView::Video(video)) => self.removed.contains(&(section, video.video_id.clone())),
            _ => false,
        }
    }

    fn is_visible(&self, section: usize) -> bool {
        let count = self.sections.get(section).map_or(0, |section| section.cards.len());
        !self.is_emptied && (0..count).any(|index| !self.is_removed(section, index))
    }

    fn removal(&self, section: usize, index: usize) -> Option<Removal> {
        let content = self.sections.get(section)?;
        let Some(CardView::Video(video)) = content.cards.get(index) else { return None };
        let token = content.removals.get(&video.video_id)?.clone();
        Some(Removal { token, section, video_id: video.video_id.clone() })
    }

    fn remove(&mut self, removal: Removal, cx: &mut Context<Self>) {
        if self.removed.insert((removal.section, removal.video_id.clone())) {
            self.lay_out();
            cx.emit(removal);
            cx.notify();
        }
    }

    // The nearest row with a card from there on, or else the last one before.
    fn focus_item(&self, from: usize, is_down: bool, window: &mut Window, cx: &mut Context<Self>) {
        let card = |index: usize| match *self.rows.get(index)? {
            Row::Item { section, index } => self.sections.get(section)?.cards.get(index)?.state(),
            _ => None,
        };
        let below = || (from..self.rows.len()).find_map(card);
        let above = || (0..=from.min(self.rows.len())).rev().find_map(card);
        let found = if is_down { below().or_else(above) } else { above().or_else(below) };
        if let Some(card) = found {
            window.focus(&card.focus(cx).clone(), cx);
            cx.notify();
        }
    }

    // In a list, the arrows go from card to card.
    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(focus) = window.focused(cx).filter(|_| !event.keystroke.modifiers.modified()) else { return };
        let on = self.rows.iter().enumerate().find_map(|(row, kind)| match *kind {
            Row::Item { section, index } if self.sections.get(section)?.cards.get(index)?.has_focus(&focus) => {
                Some((row, section, index))
            }
            _ => None,
        });
        let Some((row, section, index)) = on else { return };
        match event.keystroke.key.as_str() {
            "up" => self.focus_item(row.saturating_sub(1), false, window, cx),
            "down" => self.focus_item(row + 1, true, window, cx),
            "home" => self.focus_item(0, true, window, cx),
            "end" => self.focus_item(self.rows.len(), false, window, cx),
            "delete" => {
                let Some(removal) = self.removal(section, index) else { return };
                self.remove(removal, cx);
                self.focus_item(row, true, window, cx);
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    // Scrolls to the card that Tab has just reached.
    fn reveal_focused(&mut self, window: &Window, cx: &App) {
        let focus = window.focused(cx);
        if focus == self.focused {
            return;
        }
        self.focused.clone_from(&focus);
        let Some(focus) = focus.filter(|_| window.last_input_was_keyboard()) else { return };
        let found = self.sections.iter().enumerate().find_map(|(section, content)| {
            Some((section, content.cards.iter().position(|card| card.has_focus(&focus))?))
        });
        let Some((section, index)) = found else { return };
        let Some(row) = self.row_of(section, index) else { return };
        reveal_row(&self.list, row, &mut self.focused_row);
        self.reveal_on_shelf(section, index, window, cx);
    }

    fn row_of(&self, section: usize, index: usize) -> Option<usize> {
        self.rows.iter().position(|row| match *row {
            Row::Line { section: own, first, count, borrowed } => {
                own == section && (first..first + count).contains(&index) || own + 2 == section && index < borrowed
            }
            Row::Shelf { section: own, .. } => own == section,
            Row::Item { section: own, index: shown } => own == section && shown == index,
            _ => false,
        })
    }

    // Slides the shelf to the card, if it's on one.
    fn reveal_on_shelf(&self, section: usize, index: usize, window: &Window, cx: &App) {
        let is_on_shelf = |row: &Row| matches!(*row, Row::Shelf { section: own, .. } if own == section);
        if let Some(content) = self.sections.get(section).filter(|_| self.rows.iter().any(is_on_shelf)) {
            let width = page_width(window, cx) - 2.0 * (self.margin)(window, cx);
            let (card, gap) = match small_gap(content.size) {
                Some(gap) if section_has_posts(content) => (TILE_WIDTH, gap),
                Some(gap) => (SMALL_CARD, gap),
                None => (card_width(width, self.columns.of(content)), GAP),
            };
            let start = (card + gap) * index as f32;
            content.strip.reveal(start, start + card);
        }
    }

    // How many cards are in the grid that goes on after the shelf below this one.
    fn can_lend(&self, section: usize) -> usize {
        match self.sections.get(section + 1..section + 3) {
            Some([shelf, grid])
                if matches!(shelf.layout, Layout::Shelf | Layout::Folded)
                    && grid.is_more_of(&self.sections[section]) =>
            {
                grid.cards.len()
            }
            _ => 0,
        }
    }

    fn set_columns(&mut self, columns: Columns) {
        let place = self.top_place();
        let offset = self.list.logical_scroll_top().offset_in_item;
        self.columns = columns;
        self.lay_out();
        self.scroll_to_place(place, offset);
    }

    // What is at the top of the window: a section, and either its title or how many of all its cards come before.
    fn top_place(&self) -> Option<(usize, Option<usize>)> {
        self.place_of(self.rows.get(self.list.logical_scroll_top().item_ix)?)
    }

    fn place_of(&self, row: &Row) -> Option<(usize, Option<usize>)> {
        let (section, first) = match *row {
            Row::Title(section) => return Some((section, None)),
            Row::Line { section, first, .. } => (section, first),
            Row::Item { section, index } => (section, index),
            Row::Shelf { section, .. } => (section, 0),
            Row::Fold { section, .. } => (section, self.sections.get(section)?.cards.len()),
            _ => return None,
        };
        Some((section, Some(self.sections.get(section)?.cards.place(first))))
    }

    fn scroll_to_place(&self, place: Option<(usize, Option<usize>)>, offset_in_item: Pixels) {
        let Some(place) = place else { return };
        let is_before = |row: &Row| self.place_of(row).is_some_and(|other| other <= place);
        if let Some(item_ix) = self.rows.iter().rposition(is_before) {
            self.list.scroll_to(ListOffset { item_ix, offset_in_item });
        }
    }

    fn fold(&mut self, section: usize, cx: &mut Context<Self>) {
        let Some(content) = self.sections.get_mut(section) else { return };
        content.is_unfolded = !content.is_unfolded;
        let is_folded = !content.is_unfolded;
        let top = self.list.logical_scroll_top().item_ix;
        self.lay_out();
        let title = self.rows.iter().position(|row| *row == Row::Title(section));
        // What was at the top of the window is gone.
        if let Some(title) = title.filter(|title| is_folded && *title < top) {
            self.list.scroll_to(ListOffset { item_ix: title, ..Default::default() });
        }
        cx.notify();
    }

    fn render_title(&self, index: usize, section: &SectionView, width: f32, cx: &Context<Self>) -> Div {
        let theme = cx.global::<Theme>();
        let is_first = index == usize::from(self.header.is_some());
        let is_dense = section.size == CardSize::Dense;
        let is_folded = section.layout == Layout::Folded;
        let more = section.more.as_ref().map(|(label, place)| {
            let (place, hover) = (place.clone(), theme.link.opacity(0.15));
            focusable(("section-more", index), theme)
                .h(px(36.0))
                .px(px(14.0))
                .flex()
                .items_center()
                .rounded_full()
                .hover(move |style| style.bg(hover))
                .text_size(px(14.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.link)
                .child(label.clone())
                .on_click(cx.listener(move |_, _, _, cx| cx.emit(PageEvent::Go(place.clone()))))
        });
        let has_subtitle = section.subtitle.is_some();
        let beside_more = if more.is_some() { BESIDE_MORE } else { 0.0 };
        let below = room_below_title(section);
        let title =
            div().text_size(px(20.0)).line_height(px(28.0)).headline().truncate().children(section.title.clone());
        let play = section.play.as_ref().map(|(label, event)| {
            let event = event.clone();
            plain(("play-all", index), theme)
                .my(px(-6.0))
                .child(Icon::Play.view(BUTTON_ICON, theme.text))
                .child(label.clone())
                .on_click(cx.listener(move |_, _, _, cx| cx.emit(event.clone())))
        });
        let title = div().flex().items_center().gap_2().child(title.min_w_0()).children(play);
        let subtitle = section.subtitle.clone().map(|subtitle| {
            let text = div().text_color(theme.text_secondary);
            if is_dense {
                text.text_size(px(12.0)).line_height(px(18.0)).truncate().child(subtitle)
            } else {
                let text = text.text_size(px(14.0)).line_height(px(20.0)).max_w(px(MAX_SUBTITLE));
                text.line_clamp(2).text_ellipsis().child(subtitle)
            }
        });
        // The button is taller than the title, and doesn't move it.
        let line = div()
            .relative()
            .min_h(px(28.0))
            .when(is_folded, |line| line.pl_2())
            .child(div().when(more.is_some(), |text| text.pr(px(120.0))).child(title).children(subtitle))
            .children(
                more.map(|more| div().absolute().right_0().top(px(if has_subtitle { 3.0 } else { -5.0 })).child(more)),
            );
        let title = div().w(px(width));
        if is_dense {
            let above = div().h(px(1.0)).mb(px(LINE_BELOW)).bg(theme.outline);
            title.when(!is_first, |title| title.child(above)).child(line).pb(px(below))
        } else if is_folded {
            let top = if is_first { 0.0 } else { FOLDED_TOP };
            title.pt(px(top + beside_more)).pb(px(below)).child(line)
        } else {
            title.pt_2().pb(px(below)).child(line)
        }
    }

    // How much is free above the cards in this row.
    fn room_above(&self, row: usize) -> f32 {
        match row.checked_sub(1).and_then(|above| self.rows.get(above)) {
            Some(Row::Fold { .. }) => 0.0,
            Some(Row::Order) => BELOW_ORDER,
            Some(Row::Title(section)) => self.sections.get(*section).map_or(GAP, room_below_title),
            _ => GAP,
        }
    }

    fn render_fold(&self, section: usize, is_unfolded: bool, width: f32, cx: &Context<Self>) -> Div {
        let theme = cx.global::<Theme>();
        let (label, icon) = match is_unfolded {
            true => (word(Word::ShowLess, cx), Icon::ExpandLess),
            false => (word(Word::ShowMore, cx), Icon::ExpandMore),
        };
        let (hover, outline, ring) = (theme.chip, theme.outline, theme.text);
        let line = || div().flex_1().h(px(1.0)).bg(outline);
        let button = focusable(("fold", section), theme)
            .w(px(FOLD_WIDTH.min(width)))
            .h(px(40.0))
            .flex()
            .items_center()
            .justify_center()
            .gap_2()
            .rounded_full()
            .border_1()
            .border_color(outline)
            .focus_visible(move |style| style.border_color(ring))
            .hover(move |style| style.bg(hover))
            .text_size(px(14.0))
            .font_weight(FontWeight::MEDIUM)
            .child(label)
            .child(icon.view(24.0, theme.text))
            .on_click(cx.listener(move |this, _, _, cx| this.fold(section, cx)));
        div().w(px(width)).flex().items_center().child(line()).child(button).child(line())
    }

    fn render_row(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let is_near_end = index + LOAD_AHEAD >= self.rows.len();
        if is_near_end && self.next.is_some() && self.load.is_none() && self.status == Status::Ready {
            self.load_more(cx);
        }
        let row_index = index;
        let Some(row) = self.rows.get(index) else { return div().into_any_element() };
        let theme = cx.global::<Theme>();
        let margin = (self.margin)(window, cx);
        let width = page_width(window, cx) - 2.0 * margin;
        let content = match *row {
            Row::Header => return div().w_full().children(self.header.clone()).into_any_element(),
            Row::Chips => self.render_chips(width, window, cx),
            Row::Order => {
                let button = plain("sort-feed", theme)
                    .child(Icon::Sort.view(BUTTON_ICON, theme.text))
                    .child(word(Word::SortBy, cx))
                    .on_click(cx.listener(|this, event, window, cx| this.open_order_menu(event, window, cx)));
                div().flex().justify_end().pb(px(BELOW_ORDER)).child(button).child(self.order_menu.clone())
            }
            Row::Status if self.is_waiting() => self.render_placeholder(width, window, cx),
            Row::Status => div().py_16().flex().justify_center().child(self.render_status(theme, cx)),
            Row::Title(section) => {
                let spot = TextSpot { part: TITLE, row: section as u64 };
                let Some(section) = self.sections.get(section) else { return div().into_any_element() };
                let room = width;
                let width = match self.layout_of(section) {
                    Layout::List => self.item_width(window, cx),
                    _ if small_gap(section.size).is_some() => small_width(width + 2.0 * MARGIN, section.size),
                    _ => width,
                };
                centred(self.render_title(row_index, section, width, cx).text_spot(spot), width, room)
            }
            Row::Fold { section, is_unfolded } => {
                let is_last = matches!(self.rows.get(row_index + 1), Some(Row::End));
                self.render_fold(section, is_unfolded, width, cx).when(is_last, |fold| fold.pb(px(MARGIN)))
            }
            Row::Line { section: index, first, count, borrowed } => {
                let Some(section) = self.sections.get(index) else { return div().into_any_element() };
                let card_width = card_width(width, self.columns.of(section));
                let lender = self.sections.get(index + 2).map_or(&[][..], |section| &section.cards);
                let own = section.cards.iter().enumerate().skip(first).take(count);
                let own = own.map(|(place, card)| (card_spot(index, place), card));
                let lent = lender.iter().take(borrowed).enumerate();
                let lent = lent.map(|(place, card)| (card_spot(index + 2, place), card));
                let cards = own.chain(lent).enumerate();
                let is_before_fold = matches!(self.rows.get(row_index + 1), Some(Row::Fold { .. }));
                let bottom = if is_before_fold { FOLD_GAP } else { LINE_GAP };
                let margin = Margin::in_grid(GAP).below(self.room_above(row_index));
                div().flex().items_start().gap(px(GAP)).pb(px(bottom)).children(cards.map(|(index, (spot, card))| {
                    mixed_card(index, card, section.is_shorts, card_width, margin, theme, cx).text_spot(spot)
                }))
            }
            Row::Shelf { section, .. } => {
                let place = section;
                let Some(section) = self.sections.get(section) else { return div().into_any_element() };
                let room = width;
                let bottom = if section.size == CardSize::Dense { LINE_ABOVE } else { LINE_GAP };
                let shelf = match small_gap(section.size) {
                    Some(gap) => {
                        let small = small_width(width + 2.0 * MARGIN, section.size);
                        centred(render_small_shelf(place, section, small, gap, window, cx), small, room)
                    }
                    None => {
                        let room_above = self.room_above(row_index);
                        div().child(self.render_shelf(place, section, width, room_above, window, cx))
                    }
                };
                shelf.pb(px(bottom))
            }
            Row::Item { section, index } => {
                let cards = self.sections.get(section).map_or(&[][..], |section| &section.cards);
                let Some(card) = cards.get(index) else { return div().into_any_element() };
                let width = self.item_width(window, cx);
                let spot = card_spot(section, index);
                match card {
                    CardView::Post(post) => {
                        let post = post_card("item", post, POST_WIDTH.min(width), theme, cx).text_spot(spot);
                        return self.frame_row(
                            row_index,
                            div().w(px(width)).mx_auto().pb(px(POST_GAP)).child(post),
                            margin,
                        );
                    }
                    CardView::Video(video) if video.about.is_some() => {
                        let id = &video.video_id;
                        let player = match self.trailer.clone().filter(|player| player.read(cx).video_id == *id) {
                            Some(player) => player,
                            None => {
                                let (id, state) = (id.clone(), video.state.clone());
                                cx.new(|cx| TrailerPlayer::new(id, state, cx))
                            }
                        };
                        let theme = cx.global::<Theme>();
                        let trailer = trailer_card(video, &player, width, theme, cx)
                            .text_spot(spot)
                            .mx_auto()
                            .pb(px(TRAILER_GAP));
                        self.trailer = Some(player);
                        return self.frame_row(row_index, trailer, margin);
                    }
                    _ => {}
                }
                let gap = if index + 1 == cards.len() { SECTION_GAP } else { GAP };
                let picture = (width * PICTURE_SHARE).clamp(MIN_PICTURE, MAX_PICTURE);
                let remove = self.removal(section, index).map(|removal| {
                    remove_button(theme).on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                        this.remove(removal.clone(), cx);
                        if event.is_keyboard() {
                            this.focus_item(row_index, true, window, cx);
                        }
                    }))
                });
                let reach = if remove.is_some() { Margin::BESIDE_BUTTON } else { Margin::ROW };
                let reach = reach.below(self.room_above(row_index));
                let card = row_card("item", card, picture, reach, theme, cx).text_spot(spot);
                div().pb(px(gap)).child(feed_row(card, remove, width))
            }
            Row::End if self.status == Status::MoreFailed => {
                div().h(px(END_HEIGHT)).child(failure("More videos didn't load.", theme, cx, Self::retry))
            }
            Row::End if self.status == Status::Paused && self.load.is_none() => {
                div().h(px(END_HEIGHT)).child(pause(theme, cx, Self::retry))
            }
            Row::End if self.next.is_some() || self.load.is_some() => {
                div().h(px(END_HEIGHT)).flex().justify_center().child(spinner(theme))
            }
            Row::End => div().h(px(1.0)),
        };
        self.frame_row(index, content, margin)
    }

    fn frame_row(&self, index: usize, content: Div, margin: f32) -> AnyElement {
        // Without a header, the chips have their own room above the list.
        let is_first = index == usize::from(self.header.is_some()) && !self.has_chips();
        let top = match self.rows.get(index) {
            Some(Row::Title(section)) if self.sections.get(*section).is_some_and(|it| it.size == CardSize::Dense) => {
                DENSE_TOP
            }
            Some(Row::Item { section, index })
                if self.header.is_some()
                    && matches!(
                        self.sections.get(*section).and_then(|it| it.cards.get(*index)),
                        Some(CardView::Post(_))
                    ) =>
            {
                ABOVE_POSTS
            }
            _ => MARGIN,
        };
        div()
            .id(("row", index))
            .w_full()
            .px(px(margin))
            // The chips stay, like the header.
            .when(!matches!(self.rows.get(index), Some(Row::Chips | Row::Order)), |row| row.opacity(self.shown))
            .when(is_first, |row| row.pt(px(top)))
            .child(content)
            .into_any_element()
    }

    // A list lines up with the shelves and grids around it, and is centred without any.
    fn item_width(&self, window: &Window, cx: &App) -> f32 {
        let width = page_width(window, cx) - 2.0 * (self.margin)(window, cx) - self.side;
        if self.sections.iter().all(|section| self.layout_of(section) == Layout::List) {
            list_width(window, cx).min(width)
        } else {
            width
        }
    }

    fn render_shelf(
        &self,
        place: usize,
        section: &SectionView,
        width: f32,
        room_above: f32,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let theme = cx.global::<Theme>();
        let is_shorts = section.is_shorts;
        let columns = self.columns.of(section);
        let card_width = card_width(width, columns);
        let picture_height = match is_shorts {
            true => card_width * 16.0 / 9.0,
            false if section_has_posts(section) => TILE_HEIGHT,
            false => card_width * 9.0 / 16.0,
        };
        let margin = Margin::in_grid(GAP).below(room_above);
        let step = (card_width + GAP) * f32::from(u16::try_from(columns).unwrap_or(1));
        let cards = section.cards.iter().enumerate();
        let line = div().items_start().gap(px(GAP)).children(cards.map(|(index, card)| {
            mixed_card(index, card, is_shorts, card_width, margin, theme, cx).text_spot(card_spot(place, index))
        }));
        let size = [width, step, (picture_height - ARROW) / 2.0];
        section.strip.view_cards("shelf", line, size, margin.around, window, cx).into_any_element()
    }

    fn render_chips(&self, width: f32, window: &Window, cx: &Context<Self>) -> Div {
        let theme = cx.global::<Theme>();
        let chips = self.chips.iter().enumerate().map(|(index, chip)| {
            let hover = theme.chip_hover;
            let is_link = !chip.is_selected && (chip.token.is_some() || chip.is_first_page);
            let base = div().id(index);
            if is_link { reachable(base, theme.text) } else { base }
                .h(px(CHIP_HEIGHT))
                .px_3()
                .flex()
                .flex_none()
                .items_center()
                .rounded(px(8.0))
                .text_size(px(14.0))
                .font_weight(FontWeight::MEDIUM)
                .child(chip.name.clone())
                .when(is_link, |button| {
                    button.cursor_pointer().hover(move |style| style.bg(hover)).on_click(cx.listener(
                        move |this, _, _, cx| match this.chips.get(index).and_then(|chip| chip.token.clone()) {
                            Some(token) => this.open_chip(token, cx),
                            None => this.open_first_page(cx),
                        },
                    ))
                })
                .map(|button| chip_colors(button, index, chip.is_selected, theme))
        });
        let line = div().gap_3().children(chips);
        div().h(px(CHIPS_HEIGHT)).flex().items_center().child(self.chip_strip.view(
            "chips",
            line,
            [width, width * 0.75, (CHIP_HEIGHT - ARROW) / 2.0],
            window,
            cx,
        ))
    }

    fn render_placeholder(&self, width: f32, window: &Window, cx: &App) -> Div {
        let theme = cx.global::<Theme>();
        let height = f32::from(window.viewport_size().height);
        let of = match self.placeholder {
            Placeholder::Grid(GridOf::Shorts) => Some(GridOf::Shorts),
            _ if self.is_list || self.placeholder == Placeholder::List => None,
            Placeholder::Grid(of) => Some(of),
            _ => Some(GridOf::Videos),
        };
        let Some(of) = of else {
            let width = list_width(window, cx).min(width - self.side);
            let picture = (width * PICTURE_SHARE).clamp(MIN_PICTURE, MAX_PICTURE);
            return div().child(placeholder_rows(picture, GAP, height, theme).w(px(width)).mx_auto());
        };
        let columns = if of == GridOf::Shorts { self.columns.shorts } else { self.columns.cards };
        let shape = GridShape { of, columns, card: card_width(width, columns), line_gap: LINE_GAP, height };
        div().child(grid(&shape, theme))
    }

    fn render_status(&self, theme: &Theme, cx: &Context<Self>) -> AnyElement {
        if matches!(self.status, Status::Failed(_)) {
            let message = "This page didn't load. Check your internet connection.";
            return failure(message, theme, cx, Self::retry).child(go_button(theme, cx)).into_any_element();
        }
        if self.status == Status::Paused {
            return pause(theme, cx, Self::retry).into_any_element();
        }
        if !self.sections.is_empty() && !self.is_emptied && self.removed.is_empty() {
            return all_hidden(theme).into_any_element();
        }
        let Some(outside) = &self.outside else {
            let (title, text) = self.message.clone().unwrap_or_else(|| ("Nothing here yet".into(), None));
            return notice(title, text, theme).into_any_element();
        };
        let (title, text) = self.message.clone().unwrap_or_else(|| (outside.title.clone(), Some(outside.text.clone())));
        let url = outside.url.clone();
        let button = pill("outside", theme)
            .mt_2()
            .child("Open in browser")
            .child(Icon::External.view(20.0, theme.text))
            .on_click(move |_, _, cx| open_in_browser(&url, cx));
        notice(title, text, theme).child(button).into_any_element()
    }
}

impl Render for FeedView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.sift(cx) {
            // Without the chips, there would be no way back to all videos.
            if !self.has_chips() && self.chips.iter().any(|chip| chip.is_selected && !chip.is_first_page) {
                self.open_first_page(cx);
            }
            self.fill(cx);
        }
        let margin = (self.margin)(window, cx);
        let width = page_width(window, cx) - 2.0 * margin;
        let per_row = if self.has_per_row { cx.global::<Settings>().feel.per_row } else { PerRow::Automatic };
        let columns = Columns {
            cards: per_row.columns(fitting(width, MIN_CARD)),
            compact: per_row.columns(fitting(width, MIN_COMPACT)),
            shorts: per_row.columns(fitting(width, MIN_SHORT)),
        };
        if columns != self.columns || self.rows.is_empty() {
            self.set_columns(columns);
        }
        self.reveal_focused(window, cx);
        self.shown = self.entrance.follow(window, cx);
        let page = div().size_full().flex().flex_col();
        let page = if self.header.is_none() && self.has_chips() {
            page.child(self.render_chips(width, window, cx).flex_none().mx(px(margin)))
        } else {
            page
        };
        if self.header.is_none() && self.is_waiting() {
            // They stay in place once they're there.
            let has_chips = self.has_chips();
            let hides_chips = self.sieve.as_ref().is_some_and(Sieve::hides_chips);
            let awaits_chips = self.placeholder == Placeholder::GridWithChips && !has_chips && !hides_chips;
            let content = self.render_placeholder(width, window, cx).opacity(self.shown);
            let theme = cx.global::<Theme>();
            return page
                .when(awaits_chips, |page| {
                    let line = div().flex_none().h(px(CHIPS_HEIGHT)).mx(px(margin)).flex().items_center();
                    page.child(line.child(chips(theme)))
                })
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .overflow_hidden()
                        .px(px(margin))
                        .when(!has_chips && !awaits_chips, |view| view.pt(px(MARGIN)))
                        .child(content),
                );
        }
        if self.header.is_none() && !self.has_cards() {
            let status = self.render_status(cx.global::<Theme>(), cx);
            return page.child(div().flex_1().flex().items_center().justify_center().px(px(margin)).child(status));
        }
        let rows = list(self.list.clone(), cx.processor(Self::render_row));
        page.on_key_down(cx.listener(Self::on_key)).child(rows.with_overhang(px(HOVER_MARGIN)).w_full().flex_1())
    }
}

fn card_spot(section: usize, index: usize) -> TextSpot {
    TextSpot { part: CARD, row: (section as u64) << 32 | index as u64 }
}

impl FeedView {
    pub fn what_follows(&self) -> More {
        More::of(self.next.is_some(), self.load.is_some())
    }
}

impl Findable for FeedView {
    fn texts(&mut self, texts: &mut Texts, cx: &mut Context<Self>) {
        for (place, section) in self.sections.iter().enumerate().filter(|(place, _)| self.is_visible(*place)) {
            let title = TextSpot { part: TITLE, row: place as u64 };
            [&section.title, &section.subtitle].into_iter().flatten().for_each(|text| texts.add_at(title, text));
            for (index, card) in section.cards.iter().enumerate().filter(|(index, _)| !self.is_removed(place, *index)) {
                tell_card(card, card_spot(place, index), texts, cx);
            }
        }
    }

    fn scrollers(&self, _: TextSpot, _: &Context<Self>) -> Vec<Scroller> {
        self.scroller().into_iter().collect()
    }

    fn show(&mut self, spot: TextSpot, window: &mut Window, cx: &mut Context<Self>) -> Option<Pixels> {
        let (section, index) = ((spot.row >> 32) as usize, (spot.row & u64::from(u32::MAX)) as usize);
        let row = match spot.part {
            CARD => self.row_of(section, index).or_else(|| {
                // Only a section with a button for the rest leaves cards out.
                self.sections.get_mut(section)?.is_unfolded = true;
                self.lay_out();
                self.row_of(section, index)
            }),
            TITLE => self.rows.iter().position(|row| *row == Row::Title(spot.row as usize)),
            _ => Some(0),
        };
        self.list.scroll_to(ListOffset { item_ix: row?, offset_in_item: px(0.0) });
        self.unfold(spot, window, cx);
        None
    }

    fn unfold(&mut self, spot: TextSpot, window: &mut Window, cx: &mut Context<Self>) {
        if spot.part == CARD {
            let (section, index) = ((spot.row >> 32) as usize, (spot.row & u64::from(u32::MAX)) as usize);
            self.reveal_on_shelf(section, index, window, cx);
            let card = self.sections.get(section).and_then(|section| section.cards.get(index));
            if let Some(CardView::Post(post)) = card {
                post.unfold();
            }
        }
        cx.notify();
    }

    fn more(&self, _: &Context<Self>) -> More {
        self.what_follows()
    }

    fn load_next(&mut self, cx: &mut Context<Self>) {
        if self.load.is_none() {
            self.empty_pages = 0;
            self.load_more(cx);
            cx.notify();
        }
    }
}

fn is_first_page(chip: &Chip) -> bool {
    chip.is_selected && chip.token.is_none()
}

impl From<Chip> for ChipView {
    fn from(chip: Chip) -> Self {
        let is_first_page = is_first_page(&chip);
        Self { name: chip.name.into(), token: chip.token, is_selected: chip.is_selected, is_first_page }
    }
}

impl SectionView {
    fn new(title: Option<SharedString>, section: &mut Section) -> Self {
        Self {
            title,
            subtitle: section.subtitle.take().map(|text| text.split_whitespace().collect::<Vec<_>>().join(" ").into()),
            more: section.more.take().map(|more| (more.label.into(), more.page.into())),
            play: play_of(section),
            layout: section.layout,
            size: section.size,
            is_unfolded: false,
            is_shelf: matches!(section.layout, Layout::Shelf | Layout::Folded)
                && !section.cards.iter().all(|card| matches!(card, Card::Short(_))),
            cards: CardList::default(),
            is_shorts: false,
            strip: Strip::default(),
            removals: HashMap::new(),
        }
    }

    // A section can mix both kinds. A Short is shaped like a video then.
    fn find_shape(&mut self) {
        self.is_shorts = !self.cards.is_empty() && self.cards.iter().all(CardView::is_short);
    }

    fn is_more_of(&self, other: &Self) -> bool {
        self.layout == other.layout && self.title.is_none() && self.is_shorts == other.is_shorts
    }
}

impl Columns {
    fn of(self, section: &SectionView) -> usize {
        match section.size {
            _ if section.is_shorts => self.shorts,
            CardSize::Compact => self.compact,
            CardSize::ExtraCompact => self.shorts,
            CardSize::Normal | CardSize::Fixed | CardSize::Dense => self.cards,
        }
    }
}

fn play_of(section: &mut Section) -> Option<(SharedString, PageEvent)> {
    if let Some(play) = section.play.take() {
        return Some((play.label.into(), PageEvent::Go(play.page.into())));
    }
    let play = section.play_videos.take()?;
    let known = |id: &str| {
        section.cards.iter().find_map(|card| match card {
            Card::Video(video) if video.video_id == id => Some(Queued::from(&VideoCard::from(video.clone()))),
            _ => None,
        })
    };
    let videos = play.ids.iter().map(|id| known(id).unwrap_or_else(|| Queued::from(id))).collect();
    Some((play.label.into(), PageEvent::Act(Action::PlayAll(videos))))
}

// The narrowest cards have a square picture where the others have one in a wide frame.
fn shaped(mut card: CardView, size: CardSize) -> CardView {
    if let CardView::Playlist(playlist) = &mut card {
        playlist.is_square = size == CardSize::ExtraCompact;
    }
    card
}

fn render_small_shelf(
    place: usize,
    section: &SectionView,
    width: f32,
    gap: f32,
    window: &Window,
    cx: &Context<FeedView>,
) -> Stateful<Div> {
    let theme = cx.global::<Theme>();
    let margin = Margin::in_grid(gap);
    let cards = section
        .cards
        .iter()
        .enumerate()
        .map(|(index, card)| small_card(index, card, margin, theme, cx).text_spot(card_spot(place, index)));
    let line = div().items_start().gap(px(gap)).children(cards);
    let picture_height = match section.cards.first() {
        Some(CardView::Game(_)) => BOX_HEIGHT,
        Some(CardView::Post(_)) => TILE_HEIGHT,
        _ => SMALL_CARD / VIDEO_ASPECT,
    };
    section.strip.view("shelf", line, [width, width, (picture_height - ARROW) / 2.0], window, cx)
}

// It can be wider than the room, and then reaches out of it on both sides.
fn centred(child: impl IntoElement, width: f32, room: f32) -> Div {
    div().ml(px((room - width) / 2.0)).w(px(width)).child(child)
}

fn room_below_title(section: &SectionView) -> f32 {
    let has_stack = matches!(section.cards.first(), Some(CardView::Playlist(_)));
    if section.size == CardSize::Dense {
        return if has_stack { 11.0 } else { 15.0 };
    }
    if section.layout != Layout::Folded {
        return 16.0;
    }
    let beside_more = if section.more.is_some() { BESIDE_MORE } else { 0.0 };
    14.0 + beside_more - if has_stack { STACK_HEIGHT } else { 0.0 }
}

fn section_has_posts(section: &SectionView) -> bool {
    matches!(section.cards.first(), Some(CardView::Post(_)))
}

fn small_gap(size: CardSize) -> Option<f32> {
    match size {
        CardSize::Fixed => Some(FIXED_GAP),
        CardSize::Dense => Some(DENSE_GAP),
        _ => None,
    }
}

// How much of a page takes up a line of small cards.
#[expect(clippy::cast_precision_loss, reason = "a window has few columns")]
pub fn small_width(page: f32, size: CardSize) -> f32 {
    let gap = small_gap(size).unwrap_or(GAP);
    let step = SMALL_CARD + gap;
    fitting_steps(page - 2.0 * MARGIN + gap, step) as f32 * step
}

// The width of the rows of a `Layout::List`, which are centred.
pub fn list_width(window: &Window, cx: &App) -> f32 {
    (page_width(window, cx) - 2.0 * MARGIN).min(MAX_LIST_WIDTH)
}

fn fitting(width: f32, min_card: f32) -> usize {
    fitting_steps(width + GAP, min_card + GAP)
}

#[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a window has few columns")]
fn fitting_steps(width: f32, step: f32) -> usize {
    ((width / step) as usize).max(1)
}

fn card_width(width: f32, columns: usize) -> f32 {
    let columns = f32::from(u16::try_from(columns).unwrap_or(1));
    // Whole pixels, or a long shelf drifts away from its steps.
    ((width - GAP * (columns - 1.0)) / columns).floor()
}
