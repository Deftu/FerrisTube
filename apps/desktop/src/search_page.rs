use std::collections::HashMap;
use std::mem::take;

use ferristube_backend::{Word, word};
use ferristube_innertube::{Card, Correction, FilterGroup, SearchResults, SearchSection, asks_for_shorts};
use ferristube_tidy::Part as TidyPart;
use gpui::prelude::*;
use gpui::{
    AnyElement, App, Context, Div, Entity, EventEmitter, FocusHandle, FontWeight, ListAlignment, ListOffset, ListState,
    Pixels, SharedString, Stateful, Subscription, Task, TextSpot, Window, anchored, deferred, div, list, point, px,
};
use log::Level;

use crate::artist_panel::{ARTIST, ARTIST_CARD, ArtistPanel};
use crate::autoscroll::Scroller;
use crate::backend::{Backend, unless_offline};
use crate::buttons::{BUTTON, BUTTON_ICON, outlined, plain};
use crate::card_list::{CardList, Sieve, Spot, reveal_row};
use crate::card_margin::Margin;
use crate::cards::{CardView, VideoCard, all_hidden, failure, mixed_card, notice, pause, row_card_with, spinner};
use crate::extensions::{Extensions, hides};
use crate::find::{Findable, More, Texts, tell_card};
use crate::focus_scope::FocusScope;
use crate::fonts::Headline;
use crate::form::{reachable, reachable_text};
use crate::guide::page_width;
use crate::icons::Icon;
use crate::motion::{Look, Presence};
use crate::navigation::{PageEvent, Place};
use crate::placeholder;
use crate::popover::{Origin, card, popover};
use crate::post_card::{POST_WIDTH, post_card};
use crate::scrollbar::page_scrollbar;
use crate::shelf::{Filling, HasShelf, Shelf};
use crate::subscribe_button::{SubscribeButton, SubscribeEvent};
use crate::theme::{Theme, black};
use crate::watch_page::TOP_BAR;

const MAX_WIDTH: f32 = 1280.0;
const MARGIN: f32 = 24.0;
const THUMBNAIL_SHARE: f32 = 0.4;
const MIN_THUMBNAIL: f32 = 240.0;
const MAX_THUMBNAIL: f32 = 360.0;
const GRID_GAP: f32 = 16.0;
// Up to the text of the button for filters.
const BELOW_FILTERS: f32 = 8.0;
const MIN_GRID_CARD: f32 = 190.0;
const MAX_COLUMNS: f32 = 5.0;
const COLLAPSED_LINES: usize = 2;
const OVERDRAW: f32 = 400.0;
const LOAD_AHEAD: usize = 5;
// YouTube can send page after page with nothing this app shows.
const MAX_EMPTY_PAGES: usize = 3;
const TITLE: &str = "results-title";
const CARD: &str = "result";

pub struct SearchPage {
    backend: Backend,
    // The open one is last.
    searches: Shelf<Search>,
    // Closes the filters with Escape. Only there while they're open.
    dialog: Option<Subscription>,
    dialog_look: Presence,
    dialog_focus: FocusScope,
    // What the keys were on in the last frame.
    focused: Option<FocusHandle>,
    focused_row: Option<usize>,
    _subscriptions: [Subscription; 2],
}

struct Search {
    query: SharedString,
    // What YouTube calls the filters that are on.
    params: Option<SharedString>,
    filters: Vec<Group>,
    parts: Vec<Part>,
    rows: Vec<Row>,
    // By channel.
    buttons: HashMap<SharedString, (Entity<SubscribeButton>, Subscription)>,
    list: ListState,
    sieve: Sieve,
    next: Next,
    empty_pages: usize,
    // Page after page had nothing but hidden videos, so the user has to ask for more.
    is_paused: bool,
    has_failed: bool,
    load: Option<Task<()>>,
}

#[derive(Clone)]
enum Next {
    First,
    More(String),
    End,
}

enum Part {
    Artist { panel: Entity<ArtistPanel>, _events: Subscription },
    Correction { label: SharedString, query: SharedString, original: Option<Original> },
    Results(Results),
}

struct Results {
    // "View all posts"
    link: Option<(SharedString, Place)>,
    // The results themselves have none, only a shelf.
    title: Option<SharedString>,
    cards: CardList,
    is_grid: bool,
    is_shorts: bool,
    // Between the results. Shorts have a switch of their own.
    is_shelf: bool,
    // How many are shown before "more" is clicked.
    collapsed_count: usize,
    is_expanded: bool,
    // "+3 more"
    more: SharedString,
    // How many YouTube counted, and how it says that.
    rest: Option<(usize, String)>,
}

// What a row shows, with the place of its part.
#[derive(Clone, Copy)]
enum Row {
    // Always the first one.
    Filters,
    Artist(usize),
    Correction(usize),
    Title(usize),
    Card { part: usize, index: usize },
    Grid(usize),
    // Shows the rest of a shelf.
    More(usize),
    // Leads to a page with more of a shelf.
    Link(usize),
    Line,
}

struct Original {
    label: SharedString,
    query: SharedString,
    params: Option<SharedString>,
}

struct Group {
    name: SharedString,
    filters: Vec<FilterView>,
}

struct FilterView {
    name: SharedString,
    is_selected: bool,
    is_for_shorts: bool,
    params: Option<SharedString>,
}

impl EventEmitter<PageEvent> for SearchPage {}

impl HasShelf for SearchPage {
    fn filling(&self, _: &App) -> Filling {
        self.searches.filling(|_| true)
    }

    fn drop_page(&mut self, used: u64, _: &mut Context<Self>) {
        self.searches.drop_page(used);
    }
}

impl SearchPage {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            backend: cx.global::<Backend>().clone(),
            searches: Shelf::default(),
            dialog: None,
            dialog_look: Presence::hidden(),
            dialog_focus: FocusScope::new(cx),
            focused: None,
            focused_row: None,
            _subscriptions: [
                Extensions::redraw_with_brandings(cx),
                cx.observe_global::<Extensions>(|_, cx| cx.notify()),
            ],
        }
    }

    pub fn open(&mut self, query: String, cx: &mut Context<Self>) {
        self.drop_filters();
        let known = self.searches.iter().position(|search| search.query == query);
        let search = known.map_or_else(|| Search::new(query.into()), |index| self.searches.remove(index));
        let is_waiting = matches!(search.next, Next::First) && search.load.is_none();
        self.searches.push(search);
        if is_waiting {
            self.load(self.searches.len() - 1, cx);
        }
        cx.notify();
    }

    pub fn forget(&mut self) {
        self.drop_filters();
        self.searches.clear();
    }

    // Their search isn't on screen any more, so they can't fade.
    fn drop_filters(&mut self) {
        self.dialog = None;
        self.dialog_look = Presence::hidden();
    }

    pub fn is_waiting(&self) -> bool {
        self.searches.last().is_none_or(|search| !search.has_results() && search.load.is_some())
    }

    pub fn scroller(&self) -> Option<Scroller> {
        self.searches.last().map(|search| Scroller::List(search.list.clone()))
    }

    // Searches again for the same words. `params` comes from YouTube.
    fn search_with(&mut self, params: Option<SharedString>, cx: &mut Context<Self>) {
        self.close_filters(cx);
        if let Some(search) = self.searches.last_mut() {
            search.restart(params);
            self.load(self.searches.len() - 1, cx);
        }
        cx.notify();
    }

    fn load(&mut self, index: usize, cx: &Context<Self>) {
        let Some(search) = self.searches.get_mut(index) else { return };
        let youtube = self.backend.youtube.clone();
        let (query, params, next) = (search.query.clone(), search.params.clone(), search.next.clone());
        let results = self.backend.run(async move {
            match next {
                Next::First => youtube.search(&query, params.as_deref()).await,
                Next::More(token) => youtube.more_results(&token).await,
                Next::End => Ok(SearchResults::default()),
            }
        });
        let query = search.query.clone();
        search.has_failed = false;
        search.is_paused = false;
        search.load = Some(cx.spawn(async move |this, cx| {
            let results = results.await;
            let _ = this.update(cx, |this, cx| {
                let Some(index) = this.searches.iter().position(|search| search.query == query) else { return };
                let search = &mut this.searches[index];
                search.load = None;
                match results {
                    Ok(results) => {
                        if search.add(results, cx) {
                            this.load(index, cx);
                        }
                    }
                    Err(error) => {
                        log::log!(unless_offline(&error, Level::Error), "the search didn't load: {error:#}");
                        search.has_failed = true;
                    }
                }
                cx.notify();
            });
        }));
    }

    fn retry(&mut self, cx: &mut Context<Self>) {
        if let Some(search) = self.searches.last_mut() {
            search.empty_pages = 0;
        }
        self.load(self.searches.len().saturating_sub(1), cx);
        cx.notify();
    }

    fn toggle_summary(&mut self, row: usize) {
        let Some(search) = self.searches.last() else { return };
        let Some(&Row::Card { part, index }) = search.rows.get(row) else { return };
        if let Some(CardView::Video(VideoCard { summary: Some(summary), .. })) =
            search.results(part).and_then(|results| results.cards.get(index))
        {
            summary.toggle();
            search.list.remeasure_items(row..row + 1);
        }
    }

    fn open_filters(&mut self, cx: &mut Context<Self>) {
        self.dialog_look.set(true);
        let page = cx.weak_entity();
        self.dialog = Some(cx.intercept_keystrokes(move |event, _, cx| {
            if event.keystroke.key == "escape" {
                let _ = page.update(cx, |page, cx| page.close_filters(cx));
                cx.stop_propagation();
            }
        }));
        cx.notify();
    }

    fn close_filters(&mut self, cx: &mut Context<Self>) {
        self.dialog = None;
        self.dialog_look.set(false);
        cx.notify();
    }

    fn render_row(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(search) = self.searches.last() else { return div().into_any_element() };
        let is_near_end = index + LOAD_AHEAD >= search.rows.len();
        if is_near_end && search.can_go_on() {
            self.load(self.searches.len() - 1, cx);
        }
        let Some(search) = self.searches.last() else { return div().into_any_element() };
        let theme = cx.global::<Theme>();
        let width = (page_width(window, cx) - 2.0 * MARGIN).min(MAX_WIDTH);
        let picture_width = (width * THUMBNAIL_SHARE).clamp(MIN_THUMBNAIL, MAX_THUMBNAIL);
        let row = match search.rows.get(index).copied() {
            Some(Row::Filters) => render_filters_button(search, theme, cx).into_any_element(),
            Some(Row::Correction(part)) => match search.parts.get(part) {
                Some(Part::Correction { label, query, original }) => {
                    render_correction(label, query, original.as_ref(), theme, cx).into_any_element()
                }
                _ => div().into_any_element(),
            },
            Some(Row::Artist(part)) => match search.parts.get(part) {
                Some(Part::Artist { panel, .. }) => {
                    let panel = panel.clone();
                    panel.update(cx, |panel, _| (panel.width, panel.place) = (width, part));
                    div().pb_6().child(panel).into_any_element()
                }
                _ => div().into_any_element(),
            },
            Some(Row::Title(part)) => div()
                .pt_4()
                .border_t_1()
                .border_color(theme.outline)
                .text_size(px(20.0))
                .line_height(px(28.0))
                .headline()
                .text_spot(TextSpot { part: TITLE, row: part as u64 })
                .children(search.results(part).and_then(|results| results.title.clone()))
                .into_any_element(),
            Some(Row::Card { part, index: card }) => {
                let spot = card_spot(part, card);
                match search.results(part).and_then(|results| results.cards.get(card)) {
                    Some(CardView::Post(post)) => {
                        post_card(index, post, POST_WIDTH.min(width), theme, cx).text_spot(spot).into_any_element()
                    }
                    Some(card) => {
                        let button = match card {
                            CardView::Channel(channel) => search.buttons.get(&channel.id),
                            _ => None,
                        };
                        let below = match button {
                            // The card would open the channel.
                            Some((button, _)) => Some(
                                div().flex_none().child(
                                    div()
                                        .id("beside-channel")
                                        .on_click(|_, _, cx| cx.stop_propagation())
                                        .child(button.clone()),
                                ),
                            ),
                            None => render_summary(index, card, theme, cx),
                        };
                        let is_first =
                            matches!(index.checked_sub(1).and_then(|above| search.rows.get(above)), Some(Row::Filters));
                        let margin = if is_first { Margin::ROW.below(BELOW_FILTERS) } else { Margin::ROW };
                        row_card_with(index, card, below, picture_width, margin, theme, cx)
                            .text_spot(spot)
                            .into_any_element()
                    }
                    None => div().into_any_element(),
                }
            }
            Some(Row::Grid(part)) => match search.results(part) {
                Some(results) => render_grid(index, part, results, width, theme, cx).into_any_element(),
                None => div().into_any_element(),
            },
            Some(Row::More(part)) => wide_button(
                index,
                search.results(part).map(|results| results.more.clone()).unwrap_or_default(),
                Icon::ExpandMore,
                theme,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(search) = this.searches.last_mut() {
                    search.expand(index);
                    cx.notify();
                }
            }))
            .into_any_element(),
            Some(Row::Link(part)) => match search.results(part).and_then(|results| results.link.clone()) {
                Some((label, place)) => wide_button(index, label, Icon::Forward, theme)
                    .on_click(cx.listener(move |_, _, _, cx| cx.emit(PageEvent::Go(place.clone()))))
                    .into_any_element(),
                None => div().into_any_element(),
            },
            Some(Row::Line) => div().h(px(1.0)).bg(theme.outline).into_any_element(),
            None if search.has_failed => {
                failure("More results didn't load.", theme, cx, Self::retry).py_4().into_any_element()
            }
            None if search.is_paused => pause(theme, cx, Self::retry).py_4().into_any_element(),
            None if matches!(search.next, Next::End) => div().into_any_element(),
            None => div().py_4().flex().justify_center().child(spinner(theme)).into_any_element(),
        };
        let is_first = matches!(search.rows.get(index), Some(Row::Filters));
        div()
            .w_full()
            .when(!is_first, |line| line.pb_4())
            .child(div().w(px(width)).mx_auto().child(row))
            .into_any_element()
    }

    // Scrolls to the card that Tab has just reached.
    fn reveal_focused(&mut self, window: &Window, cx: &App) {
        let focus = window.focused(cx);
        if focus == self.focused {
            return;
        }
        self.focused.clone_from(&focus);
        let Some((focus, search)) = focus.filter(|_| window.last_input_was_keyboard()).zip(self.searches.last()) else {
            return;
        };
        let row = search.rows.iter().position(|row| {
            let (part, card) = match *row {
                Row::Card { part, index } => (part, Some(index)),
                Row::Grid(part) => (part, None),
                _ => return false,
            };
            search.results(part).is_some_and(|results| match card {
                Some(card) => results.cards.get(card).is_some_and(|card| card.has_focus(&focus)),
                None => results.cards.iter().any(|card| card.has_focus(&focus)),
            })
        });
        if let Some(row) = row {
            reveal_row(&search.list, row, &mut self.focused_row);
        }
    }

    fn render_filters(
        &self,
        look: Look,
        search: &Search,
        window: &Window,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = cx.global::<Theme>();
        let view = window.viewport_size();
        let height = view.height - px(TOP_BAR);
        let hover = theme.chip;
        // Once it's on, every other filter keeps it.
        let is_asked = search.params.as_deref().is_some_and(asks_for_shorts);
        let has_shorts = is_asked || !search.sieve.hides_shorts();
        let columns = search.filters.iter().enumerate().map(|(index, group)| {
            div()
                .id(("group", index))
                .flex_1()
                .min_w(px(130.0))
                .flex()
                .flex_col()
                .child(
                    div()
                        .pb_3()
                        .mb_2()
                        .border_b_1()
                        .border_color(theme.outline)
                        .font_weight(FontWeight::MEDIUM)
                        .child(group.name.clone()),
                )
                .children(
                    group
                        .filters
                        .iter()
                        .enumerate()
                        .filter(|(_, filter)| has_shorts || !filter.is_for_shorts)
                        .map(|(index, filter)| render_filter(index, filter, theme, cx)),
                )
        });
        let dialog = div()
            .id("filters")
            .track_focus(&self.dialog_focus.focus)
            .tab_group()
            .on_key_down(cx.listener(|this, event, window, cx| {
                this.dialog_focus.on_key(event, window, cx);
            }))
            .occlude()
            .max_h(height - px(48.0))
            .w(px(900.0))
            .max_w(view.width - px(48.0))
            .p_6()
            .flex()
            .flex_col()
            .gap_4()
            .overflow_y_scroll()
            .text_color(theme.text)
            .text_size(px(14.0))
            .line_height(px(20.0))
            .when(!look.is_leaving, |dialog| {
                dialog.on_mouse_down_out(cx.listener(|this, _, _, cx| this.close_filters(cx)))
            })
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_between()
                    .child(div().text_size(px(20.0)).headline().child(word(Word::SearchFilters, cx)))
                    .child(
                        reachable(div().id("close-filters"), theme.text)
                            .flex()
                            .items_center()
                            .justify_center()
                            .size(px(40.0))
                            .rounded_full()
                            .cursor_pointer()
                            .hover(move |style| style.bg(hover))
                            .child(Icon::Close.view(24.0, theme.text))
                            .on_click(cx.listener(|this, _, _, cx| this.close_filters(cx))),
                    ),
            )
            .child(div().flex().flex_none().flex_wrap().gap_6().children(columns));
        // Leaves the top bar alone, because the window is moved and closed there.
        let shade = div()
            .w(view.width)
            .h(height)
            .flex()
            .items_center()
            .justify_center()
            .bg(black(0.5 * look.value))
            .when(!look.is_leaving, InteractiveElement::occlude)
            .child(popover(look, Origin::CENTER, card(theme), dialog));
        deferred(anchored().position(point(px(0.0), px(TOP_BAR))).child(shade))
    }
}

impl Render for SearchPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.reveal_focused(window, cx);
        self.dialog_focus.follow(self.dialog.as_ref().map(|_| 0), window, cx);
        if let Some(search) = self.searches.last_mut()
            && search.sift(cx)
            && !search.has_results()
            && search.can_go_on()
        {
            self.load(self.searches.len() - 1, cx);
        }
        let theme = cx.global::<Theme>();
        let page = div().relative().size_full();
        let Some(search) = self.searches.last() else { return page };
        let filters = self.dialog_look.look(cx).map(|look| self.render_filters(look, search, window, cx));
        let page = page.children(filters);
        if search.has_results() {
            let rows = cx.processor(Self::render_row);
            return page
                .child(list(search.list.clone(), rows).size_full())
                .children(page_scrollbar(&Scroller::List(search.list.clone()), cx));
        }
        let message = if search.has_failed {
            let message = "The search didn't load. Check your internet connection.";
            failure(message, theme, cx, Self::retry).into_any_element()
        } else if search.is_paused {
            pause(theme, cx, Self::retry).into_any_element()
        } else if matches!(search.next, Next::End) && !search.parts.is_empty() {
            all_hidden(theme).into_any_element()
        } else if matches!(search.next, Next::End) {
            let advice = "Try different keywords or remove search filters";
            notice("No results found".into(), Some(advice.into()), theme).into_any_element()
        } else {
            let width = (page_width(window, cx) - 2.0 * MARGIN).min(MAX_WIDTH);
            let picture = (width * THUMBNAIL_SHARE).clamp(MIN_THUMBNAIL, MAX_THUMBNAIL);
            let height = f32::from(window.viewport_size().height);
            return page
                .flex()
                .flex_col()
                .items_center()
                .overflow_hidden()
                .child(div().flex_none().w(px(width)).child(render_filters_button(search, theme, cx)))
                .child(placeholder::rows(picture, GRID_GAP, height, theme).w(px(width)));
        };
        let width = (page_width(window, cx) - 2.0 * MARGIN).min(MAX_WIDTH);
        page.flex()
            .flex_col()
            .items_center()
            .child(div().flex_none().w(px(width)).child(render_filters_button(search, theme, cx)))
            .child(div().flex().flex_1().items_center().justify_center().child(message))
    }
}

impl Search {
    fn new(query: SharedString) -> Self {
        Self {
            query,
            params: None,
            filters: Vec::new(),
            parts: Vec::new(),
            rows: vec![Row::Filters],
            buttons: HashMap::new(),
            // The last row shows whether more is on its way.
            list: ListState::new(2, ListAlignment::Top, px(OVERDRAW)),
            sieve: Sieve::new(Spot::Search),
            next: Next::First,
            empty_pages: 0,
            is_paused: false,
            has_failed: false,
            load: None,
        }
    }

    // Keeps the filters, so that they can be changed again even if nothing comes back.
    fn restart(&mut self, params: Option<SharedString>) {
        *self = Self { params, filters: take(&mut self.filters), ..Self::new(self.query.clone()) };
    }

    fn has_results(&self) -> bool {
        self.rows.len() > 1
    }

    fn results(&self, part: usize) -> Option<&Results> {
        match self.parts.get(part)? {
            Part::Results(results) => Some(results),
            Part::Artist { .. } | Part::Correction { .. } => None,
        }
    }

    fn can_go_on(&self) -> bool {
        matches!(self.next, Next::More(_)) && self.load.is_none() && !self.has_failed && !self.is_paused
    }

    // Returns whether another page is needed to have something new to show.
    fn add(&mut self, results: SearchResults, cx: &mut Context<SearchPage>) -> bool {
        self.sift(cx);
        if !results.filters.is_empty() {
            self.filters = results.filters.into_iter().map(Into::into).collect();
        }
        let first = self.parts.len();
        self.parts.extend(results.correction.map(Part::from));
        if let Some(artist) = results.artist {
            let panel = cx.new(|cx| ArtistPanel::new(artist, &self.sieve, cx));
            let _events = cx.subscribe(&panel, |_, _, event: &PageEvent, cx| cx.emit(event.clone()));
            self.parts.push(Part::Artist { panel, _events });
        }
        for section in results.sections {
            for card in &section.cards {
                if let Card::Channel(channel) = card
                    && let Some(subscription) = &channel.subscription
                {
                    let button = cx.new(SubscribeButton::new);
                    let (id, name) = (SharedString::from(&channel.id), SharedString::from(&channel.name));
                    button.update(cx, |button, cx| {
                        button.set(id.clone(), name, subscription.is_on, subscription.bell.clone(), cx);
                    });
                    let events = cx.subscribe(&button, |_, _, event, cx| {
                        if let SubscribeEvent::Page(event) = event {
                            cx.emit(event.clone());
                        }
                    });
                    self.buttons.insert(id, (button, events));
                }
            }
            self.parts.push(Part::Results(Results::new(section, &self.sieve)));
        }
        let end = self.rows.len();
        (first..self.parts.len()).for_each(|part| self.add_rows(part));
        let count = self.rows.len() - end;
        self.list.splice(end..end + 1, count + 1);

        self.empty_pages = if count == 0 { self.empty_pages + 1 } else { 0 };
        let (is_empty, is_too_empty) = (self.parts.len() == first, self.empty_pages >= MAX_EMPTY_PAGES);
        self.next = match results.next {
            Some(token) if !(is_empty && is_too_empty) => Next::More(token),
            _ => Next::End,
        };
        self.is_paused = is_too_empty && matches!(self.next, Next::More(_));
        count == 0 && self.can_go_on()
    }

    fn add_rows(&mut self, part: usize) {
        let results = match &self.parts[part] {
            Part::Artist { .. } => return self.rows.push(Row::Artist(part)),
            Part::Correction { .. } => return self.rows.push(Row::Correction(part)),
            Part::Results(results) => results,
        };
        if results.cards.is_empty() {
            return;
        }
        if results.title.is_some() {
            self.rows.push(Row::Title(part));
        }
        if results.is_grid {
            self.rows.push(Row::Grid(part));
        } else {
            let shown = if results.is_expanded { results.cards.len() } else { results.collapsed_len() };
            self.rows.extend((0..shown).map(|index| Row::Card { part, index }));
            if shown < results.cards.len() {
                self.rows.push(Row::More(part));
            }
        }
        if results.link.is_some() {
            self.rows.push(Row::Link(part));
        }
        if results.title.is_some() {
            self.rows.push(Row::Line);
        }
    }

    // Goes through the cards again if the user hides something else now, and returns whether that's so.
    fn sift(&mut self, cx: &mut App) -> bool {
        if !self.sieve.renew(cx.global::<Extensions>().tidy()) {
            return false;
        }
        let top = self.list.logical_scroll_top();
        let place = self.rows.get(top.item_ix).and_then(|row| self.place_of(row));
        for part in &mut self.parts {
            match part {
                Part::Results(results) => {
                    results.cards.sift(Some(&self.sieve), results.is_shelf);
                    results.describe();
                }
                Part::Artist { panel, .. } => panel.update(cx, |panel, _| panel.sift(&self.sieve)),
                Part::Correction { .. } => {}
            }
        }
        self.empty_pages = 0;
        self.is_paused = false;
        self.rows.truncate(1);
        (0..self.parts.len()).for_each(|part| self.add_rows(part));
        self.list.reset(self.rows.len() + 1);
        let is_before = |row: &Row| self.place_of(row).is_some_and(|other| Some(other) <= place);
        let item_ix = self.rows.iter().rposition(is_before).unwrap_or(top.item_ix);
        self.list.scroll_to(ListOffset { item_ix, offset_in_item: top.offset_in_item });
        true
    }

    // A part, and either its title or how many of all its cards come before.
    fn place_of(&self, row: &Row) -> Option<(usize, Option<usize>)> {
        match *row {
            Row::Artist(part) | Row::Correction(part) | Row::Title(part) => Some((part, None)),
            Row::Card { part, index } => Some((part, Some(self.results(part)?.cards.place(index)))),
            Row::Grid(part) => Some((part, Some(0))),
            Row::More(part) | Row::Link(part) => Some((part, Some(self.results(part)?.cards.count()))),
            Row::Filters | Row::Line => None,
        }
    }

    // Shows the rest of the shelf or grid at `index`.
    fn expand(&mut self, index: usize) {
        let Some(&row @ (Row::More(part) | Row::Grid(part))) = self.rows.get(index) else { return };
        let Some(Part::Results(results)) = self.parts.get_mut(part) else { return };
        results.is_expanded = !results.is_expanded;
        if matches!(row, Row::Grid(_)) {
            self.list.splice(index..index + 1, 1);
            return;
        }
        let rest = results.collapsed_len()..results.cards.len();
        self.list.splice(index..index + 1, rest.len());
        self.rows.splice(index..index + 1, rest.map(|index| Row::Card { part, index }));
    }
}

impl Results {
    fn new(section: SearchSection, sieve: &Sieve) -> Self {
        let is_shelf = section.title.is_some() && !section.cards.iter().all(|card| matches!(card, Card::Short(_)));
        let rest = section.cards.len().saturating_sub(section.collapsed_count.unwrap_or(usize::MAX));
        let mut cards = CardList::default();
        cards.extend(section.cards.into_iter().map(CardView::public), Some(sieve), is_shelf);
        let mut results = Self {
            link: section.more.map(|more| (more.label.into(), more.page.into())),
            title: section.title.map(Into::into),
            cards,
            is_grid: section.is_grid,
            is_shorts: false,
            is_shelf,
            collapsed_count: section.collapsed_count.unwrap_or(usize::MAX),
            is_expanded: false,
            more: SharedString::default(),
            rest: None,
        };
        results.rest = section.rest_label.map(|label| (rest, label));
        results.describe();
        results
    }

    fn describe(&mut self) {
        self.is_shorts = self.cards.iter().all(CardView::is_short);
        let rest = self.cards.len() - self.collapsed_len();
        if rest > 0 {
            // Hidden cards don't count, which YouTube doesn't know.
            self.more = match &self.rest {
                Some((count, label)) => label.replacen(&count.to_string(), &rest.to_string(), 1).into(),
                None => format!("+{rest} more").into(),
            };
        }
    }

    fn collapsed_len(&self) -> usize {
        self.collapsed_count.min(self.cards.len())
    }
}

impl From<Correction> for Part {
    fn from(correction: Correction) -> Self {
        let original = correction.original.map(|original| Original {
            label: original.label.into(),
            query: original.query.into(),
            params: original.params.map(Into::into),
        });
        Self::Correction { label: correction.label.into(), query: correction.query.into(), original }
    }
}

impl From<FilterGroup> for Group {
    fn from(group: FilterGroup) -> Self {
        let filters = group.filters.into_iter().map(|filter| FilterView {
            name: filter.name.into(),
            is_selected: filter.is_selected,
            is_for_shorts: filter.params.as_deref().is_some_and(asks_for_shorts),
            params: filter.params.map(Into::into),
        });
        Self { name: group.name.into(), filters: filters.collect() }
    }
}

fn render_filters_button(search: &Search, theme: &Theme, cx: &Context<SearchPage>) -> Div {
    let bar = div().h(px(BUTTON)).flex().items_center().justify_end();
    if search.filters.is_empty() {
        return bar;
    }
    bar.child(
        plain("open-filters", theme)
            .child(word(Word::Filters, cx))
            .child(Icon::Filters.view(24.0, theme.text))
            .on_click(cx.listener(|this, _, _, cx| this.open_filters(cx))),
    )
}

fn render_filter(index: usize, filter: &FilterView, theme: &Theme, cx: &Context<SearchPage>) -> Stateful<Div> {
    let hover = theme.text;
    let row = div()
        .id(index)
        .py_2()
        .flex()
        .items_center()
        .justify_between()
        .gap_2()
        .text_color(if filter.is_selected { theme.text } else { theme.text_secondary })
        .when(filter.is_selected, |row| row.font_weight(FontWeight::MEDIUM))
        .child(filter.name.clone());
    let Some(params) = filter.params.clone() else { return row };
    reachable_text(row, theme.text)
        .cursor_pointer()
        .hover(move |style| style.text_color(hover))
        .when(filter.is_selected, |row| row.child(Icon::Close.view(16.0, theme.text)))
        .on_click(cx.listener(move |this, _, _, cx| this.search_with(Some(params.clone()), cx)))
}

fn render_correction(
    label: &SharedString,
    query: &SharedString,
    original: Option<&Original>,
    theme: &Theme,
    cx: &Context<SearchPage>,
) -> Div {
    let place = Place::Search(query.to_string());
    let line = |label: &SharedString| div().flex().flex_wrap().gap_1().child(label.clone());
    let link = |id: &'static str, text: &SharedString| {
        reachable_text(div().id(id), theme.text)
            .text_color(theme.link)
            .cursor_pointer()
            .hover(|style| style.underline())
            .child(text.clone())
    };
    div()
        .child(
            line(label).text_size(px(18.0)).line_height(px(26.0)).child(
                link("corrected", query)
                    .italic()
                    .font_weight(FontWeight::MEDIUM)
                    .on_click(cx.listener(move |_, _, _, cx| cx.emit(PageEvent::Go(place.clone())))),
            ),
        )
        .children(original.map(|original| {
            let params = original.params.clone();
            line(&original.label).text_size(px(14.0)).line_height(px(22.0)).child(
                link("original", &original.query)
                    .on_click(cx.listener(move |this, _, _, cx| this.search_with(params.clone(), cx))),
            )
        }))
}

fn render_summary(row: usize, card: &CardView, theme: &Theme, cx: &Context<SearchPage>) -> Option<Div> {
    let CardView::Video(VideoCard { summary: Some(summary), .. }) = card else { return None };
    if hides(TidyPart::Summaries, cx) {
        return None;
    }
    let toggle = cx.listener(move |this, _, _, cx| {
        this.toggle_summary(row);
        cx.notify();
    });
    Some(div().pt_2().child(summary.view("summary", theme, toggle)))
}

fn render_grid(
    index: usize,
    part: usize,
    results: &Results,
    width: f32,
    theme: &Theme,
    cx: &Context<SearchPage>,
) -> Div {
    let Results { cards, is_shorts, is_expanded, .. } = results;
    let (is_shorts, is_expanded) = (*is_shorts, *is_expanded);
    let columns = grid_columns(width);
    let card_width = ((width - (columns - 1.0) * GRID_GAP) / columns).floor();
    let collapsed = columns as usize * COLLAPSED_LINES;
    let shown = if is_expanded { cards.len() } else { collapsed.min(cards.len()) };
    let (label, icon) = match is_expanded {
        true => (word(Word::ShowLess, cx), Icon::ExpandLess),
        false => (word(Word::ShowMore, cx), Icon::ExpandMore),
    };
    div()
        .child(div().flex().flex_wrap().gap_x(px(GRID_GAP)).gap_y_6().children(cards[..shown].iter().enumerate().map(
            |(index, card)| {
                mixed_card(index, card, is_shorts, card_width, Margin::in_grid(GRID_GAP), theme, cx)
                    .text_spot(card_spot(part, index))
            },
        )))
        .when(cards.len() > collapsed, |grid| {
            grid.child(wide_button(index, label, icon, theme).mt_4().on_click(cx.listener(move |this, _, _, cx| {
                if let Some(search) = this.searches.last_mut() {
                    search.expand(index);
                    cx.notify();
                }
            })))
        })
}

fn grid_columns(width: f32) -> f32 {
    ((width + GRID_GAP) / (MIN_GRID_CARD + GRID_GAP)).floor().clamp(2.0, MAX_COLUMNS)
}

fn card_spot(part: usize, index: usize) -> TextSpot {
    TextSpot { part: CARD, row: (part as u64) << 32 | index as u64 }
}

impl Findable for SearchPage {
    fn texts(&mut self, texts: &mut Texts, cx: &mut Context<Self>) {
        let Some(search) = self.searches.last() else { return };
        for (place, part) in search.parts.iter().enumerate() {
            match part {
                Part::Artist { panel, .. } => panel.read(cx).tell(place, texts, cx),
                Part::Correction { .. } => {}
                Part::Results(results) => {
                    if let Some(title) = results.title.as_ref().filter(|_| !results.cards.is_empty()) {
                        texts.add(TITLE, place as u64, title);
                    }
                    for (index, card) in results.cards.iter().enumerate() {
                        tell_card(card, card_spot(place, index), texts, cx);
                    }
                }
            }
        }
    }

    fn scrollers(&self, _: TextSpot, _: &Context<Self>) -> Vec<Scroller> {
        self.scroller().into_iter().collect()
    }

    fn show(&mut self, spot: TextSpot, window: &mut Window, cx: &mut Context<Self>) -> Option<Pixels> {
        let width = (page_width(window, cx) - 2.0 * MARGIN).min(MAX_WIDTH);
        let search = self.searches.last_mut()?;
        let (part, index) = ((spot.row >> 32) as usize, (spot.row & u64::from(u32::MAX)) as usize);
        let is_it = |row: &Row| match *row {
            Row::Title(own) => spot.part == TITLE && own as u64 == spot.row,
            Row::Card { part: own, index: shown } => spot.part == CARD && own == part && shown == index,
            Row::Grid(own) => spot.part == CARD && own == part,
            Row::Artist(own) => spot.part == ARTIST_CARD && own == part || spot.part == ARTIST && own == index,
            _ => false,
        };
        // The rest of a shelf is behind a button, and so is that of a grid.
        if !search.rows.iter().any(is_it)
            && let Some(more) = search.rows.iter().position(|row| matches!(*row, Row::More(own) if own == part))
        {
            search.expand(more);
        }
        let row = search.rows.iter().position(is_it)?;
        let is_folded = search.results(part).is_some_and(|results| !results.is_expanded);
        let shown = grid_columns(width) as usize * COLLAPSED_LINES;
        if matches!(search.rows[row], Row::Grid(_)) && is_folded && index >= shown {
            search.expand(row);
        }
        search.list.scroll_to(ListOffset { item_ix: row, offset_in_item: px(0.0) });
        cx.notify();
        None
    }

    fn unfold(&mut self, spot: TextSpot, _: &mut Window, cx: &mut Context<Self>) {
        let Some(search) = self.searches.last() else { return };
        let (part, index) = ((spot.row >> 32) as usize, (spot.row & u64::from(u32::MAX)) as usize);
        if spot.part == ARTIST_CARD {
            if let Some(Part::Artist { panel, .. }) = search.parts.get(part) {
                panel.read(cx).reveal_card(index);
            }
        } else if let Some(CardView::Post(post)) = search.results(part).and_then(|results| results.cards.get(index)) {
            post.unfold();
        }
        cx.notify();
    }

    fn more(&self, _: &Context<Self>) -> More {
        let search = self.searches.last();
        search.map_or(More::Nothing, |search| More::of(matches!(search.next, Next::More(_)), search.load.is_some()))
    }

    fn load_next(&mut self, cx: &mut Context<Self>) {
        if self.searches.last().is_some_and(|search| search.load.is_none()) {
            self.retry(cx);
        }
    }
}

fn wide_button(index: usize, label: SharedString, icon: Icon, theme: &Theme) -> Stateful<Div> {
    outlined(("expand", index), theme).justify_center().child(label).child(icon.view(BUTTON_ICON, theme.text))
}
