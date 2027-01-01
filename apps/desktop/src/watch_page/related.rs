mod grid;

use anyhow::Result;
use ferristube_backend::{Word, word};
use ferristube_innertube::{Related, UpNext};
use ferristube_tidy::{Listed, Part};
use gpui::prelude::*;
use gpui::{
    AnyElement, App, AvailableSpace, Bounds, Context, Div, EventEmitter, FontWeight, Hsla, Pixels, SharedString,
    Stateful, Subscription, Task, TextSpot, Window, WindowAppearance, canvas, div, point, px, size,
};
use log::Level;

pub use self::grid::Grid;
use crate::backend::{Backend, unless_offline};
use crate::buttons::{chip_colors, outlined};
use crate::card_hover::{hover_layer, hovering};
use crate::card_list::{CardList, Sieve, Spot};
use crate::card_margin::Margin;
use crate::card_state::gone_card;
use crate::cards::{
    CardView, GROUP, SMALL_RADIUS, VIDEO_ASPECT, VideoCard, beside_title, card_frame, channel_name, failure,
    more_button, spinner,
};
use crate::extensions::{Extensions, hides};
use crate::find::{More, Texts, tell_card};
use crate::form::reachable;
use crate::navigation::PageEvent;
use crate::placeholder::{bar, block, chips};
use crate::strip::Strip;
use crate::theme::Theme;

pub const THUMBNAIL: f32 = 245.0;
const ROW: f32 = 146.0;
const ROW_GAP: f32 = 8.0;
pub const CHIPS: f32 = 48.0;
const CHIP: f32 = 32.0;
// How far the arrow would reach over the edge of the window.
const ARROW_ROOM: f32 = 5.0;
const END: f32 = 96.0;
// Rows this close to the visible part of the page are drawn too, so their pictures are ready.
const AHEAD: f32 = 300.0;
// This many pages in a row can have only hidden videos before it takes a click to go on.
const MAX_HIDDEN_PAGES: usize = 3;
pub(super) const ROWS: &str = "related";

pub struct RelatedView {
    backend: Backend,
    // Where the first row began in the last frame.
    top: Pixels,
    rows: CardList,
    sieve: Sieve,
    hidden_pages: usize,
    chips: Vec<ChipRow>,
    // The videos as they came, for the chip that has no token because it was already open.
    first_page: Option<Related>,
    strip: Strip,
    pub width: f32,
    // Set while they are tiles over a video in full screen, and not a column beside it.
    pub grid: Option<Grid>,
    // What lies over a video is dark in both themes.
    dark: Theme,
    next: Option<String>,
    // A filter was chosen, and its videos replace the ones that are shown.
    is_replacing: bool,
    has_failed: bool,
    // Without it, more only load when asked for, so that what comes after them can be reached.
    pub is_endless: bool,
    load: Option<Task<()>>,
    _subscriptions: [Subscription; 2],
}

struct ChipRow {
    name: SharedString,
    token: Option<String>,
    is_selected: bool,
}

impl EventEmitter<PageEvent> for RelatedView {}

impl RelatedView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            backend: cx.global::<Backend>().clone(),
            top: px(0.0),
            rows: CardList::default(),
            sieve: Sieve::new(Spot::Related),
            hidden_pages: 0,
            chips: Vec::new(),
            first_page: None,
            strip: Strip::default(),
            width: 0.0,
            grid: None,
            dark: Theme::new(WindowAppearance::Dark, cx),
            next: None,
            is_replacing: false,
            has_failed: false,
            is_endless: true,
            load: None,
            _subscriptions: [
                Extensions::redraw_with_brandings(cx),
                cx.observe_global::<Extensions>(|this, cx| {
                    this.sift(cx);
                    cx.notify();
                }),
            ],
        }
    }

    pub fn set(&mut self, related: Related, cx: &mut Context<Self>) {
        self.load = None;
        self.is_replacing = false;
        self.has_failed = false;
        self.rows = CardList::default();
        self.hidden_pages = 0;
        self.strip.reset();
        self.chips = related
            .chips
            .iter()
            .map(|chip| ChipRow {
                name: chip.name.clone().into(),
                token: chip.token.clone(),
                is_selected: chip.is_selected,
            })
            .collect();
        let has_first_page = related.chips.iter().any(|chip| chip.is_selected && chip.token.is_none());
        self.first_page = has_first_page.then(|| related.clone());
        self.add(related, cx);
        cx.notify();
    }

    fn add(&mut self, related: Related, cx: &mut Context<Self>) {
        self.sieve.renew(cx.global::<Extensions>().tidy());
        let (end, count) = (self.rows.len(), self.rows.count());
        let cards = related.cards.into_iter().map(CardView::public).filter(|card| !card.is_short());
        self.rows.extend(cards, Some(&self.sieve), false);
        // A page without videos that still points to another one would load forever.
        self.next = related.next.filter(|_| self.rows.count() > count);
        self.hidden_pages = if self.rows.len() == end { self.hidden_pages + 1 } else { 0 };
        self.skip_hidden_page(cx);
    }

    fn skip_hidden_page(&mut self, cx: &mut Context<Self>) {
        let is_wanted = !hides(Part::Related, cx);
        if is_wanted && self.next.is_some() && (1..MAX_HIDDEN_PAGES).contains(&self.hidden_pages) {
            self.load_more(cx);
        }
    }

    fn sift(&mut self, cx: &mut Context<Self>) {
        if !self.sieve.renew(cx.global::<Extensions>().tidy()) {
            return;
        }
        self.rows.sift(Some(&self.sieve), false);
        self.hidden_pages = usize::from(self.rows.is_empty());
        if self.load.is_none() && !self.has_failed {
            self.skip_hidden_page(cx);
        }
    }

    // Whether the user hides the video that YouTube wants to play next.
    pub fn hides(&self, next: &UpNext) -> bool {
        let listed = Listed { title: &next.title, channel: next.channel.as_deref(), ..Listed::default() };
        self.has_hidden(&next.video_id) || self.sieve.hides_listed(&listed)
    }

    pub fn has_hidden(&self, video_id: &str) -> bool {
        self.rows.hidden().any(|card| matches!(card, CardView::Video(video) if video.video_id == video_id))
    }

    pub fn length_of(&self, video_id: &str) -> Option<SharedString> {
        self.rows.iter().find_map(|row| match row {
            CardView::Video(video) if video.video_id == video_id => video.thumbnail.badge.clone(),
            _ => None,
        })
    }

    pub fn first_video(&self) -> Option<&VideoCard> {
        self.rows.iter().find_map(|row| match row {
            CardView::Video(video) => Some(video),
            _ => None,
        })
    }

    pub fn has_chips(&self) -> bool {
        !self.chips.is_empty()
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    fn has_end(&self) -> bool {
        self.next.is_some() || self.has_failed || self.load.is_some()
    }

    pub fn height(&self) -> Pixels {
        let chips = if self.has_chips() { CHIPS } else { 0.0 };
        let end = if self.has_end() { END } else { 0.0 };
        if let Some(grid) = self.grid {
            return px(grid.height(self.rows.len()) + end);
        }
        px(chips + self.rows.len() as f32 * ROW + end)
    }

    fn choose(&mut self, chosen: usize, cx: &mut Context<Self>) {
        let Some(chip) = self.chips.get(chosen) else { return };
        let Some(token) = chip.token.clone() else {
            if let Some(related) = self.first_page.clone().filter(|_| !chip.is_selected) {
                self.set(related, cx);
            }
            return;
        };
        for (index, chip) in self.chips.iter_mut().enumerate() {
            chip.is_selected = index == chosen;
        }
        self.load = None;
        self.next = Some(token);
        self.is_replacing = true;
        self.load_more(cx);
    }

    fn load_more(&mut self, cx: &mut Context<Self>) {
        if self.load.is_some() {
            return;
        }
        let Some(token) = self.next.clone() else { return };
        self.has_failed = false;
        let youtube = self.backend.youtube.clone();
        let more = self.backend.run(async move { youtube.more_related(&token).await });
        self.load = Some(cx.spawn(async move |this, cx| {
            let more = more.await;
            let _ = this.update(cx, |this, cx| this.receive(more, cx));
        }));
        cx.notify();
    }

    fn receive(&mut self, more: Result<Related>, cx: &mut Context<Self>) {
        self.load = None;
        match more {
            Ok(more) => {
                if self.is_replacing {
                    self.is_replacing = false;
                    self.rows = CardList::default();
                }
                self.add(more, cx);
            }
            Err(error) => {
                log::log!(unless_offline(&error, Level::Error), "related videos didn't load: {error:#}");
                self.has_failed = true;
            }
        }
        cx.notify();
    }

    fn go_on(&mut self, cx: &mut Context<Self>) {
        self.hidden_pages = 0;
        self.load_more(cx);
    }

    pub fn tell(&self, texts: &mut Texts, cx: &App) {
        self.rows.iter().enumerate().for_each(|(index, card)| tell_card(card, row_spot(index), texts, cx));
    }

    // In the window.
    pub fn top_of(&self, row: usize) -> Pixels {
        self.top + px(row as f32 * ROW)
    }

    pub fn what_follows(&self) -> More {
        More::of(self.next.is_some(), self.load.is_some())
    }

    pub fn load_next_page(&mut self, cx: &mut Context<Self>) {
        self.go_on(cx);
    }

    fn place(&mut self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        self.top = bounds.top();
        let visible = window.content_mask().bounds;
        let row_at = |y: Pixels| ((y - bounds.top()) / px(ROW)).max(0.0) as usize;
        let first = row_at(visible.top() - px(AHEAD));
        let end = (row_at(visible.bottom() + px(AHEAD)) + 1).min(self.rows.len());
        let mut rows = Vec::with_capacity(end.saturating_sub(first));
        for index in first..end {
            let Some(card) = self.rows.get(index) else { break };
            let mut row =
                render_row(index, card, cx.global::<Theme>(), cx).text_spot(row_spot(index)).into_any_element();
            let space = size(bounds.size.width, px(ROW - ROW_GAP)).map(AvailableSpace::Definite);
            row.prepaint_as_root(bounds.origin + point(px(0.0), px(index as f32 * ROW)), space, window, cx);
            rows.push(row);
        }
        rows
    }

    fn render_chips(&self, theme: &Theme, window: &Window, cx: &Context<Self>) -> Div {
        let chip = |(index, chip): (usize, &ChipRow)| {
            let hover = theme.chip_hover;
            reachable(div().id(("related-chip", index)), if chip.is_selected { theme.link } else { theme.text })
                .h(px(CHIP))
                .px_3()
                .flex()
                .flex_none()
                .items_center()
                .rounded(px(8.0))
                .cursor_pointer()
                .font_weight(FontWeight::MEDIUM)
                .when(!chip.is_selected, |element| element.hover(move |style| style.bg(hover)))
                .child(chip.name.clone())
                .on_click(cx.listener(move |this, _, _, cx| this.choose(index, cx)))
                .map(|element| chip_colors(element, index, chip.is_selected, theme))
        };
        let line = div().gap_3().text_size(px(14.0)).children(self.chips.iter().enumerate().map(chip));
        // The arrows are taller than the chips.
        let size = [self.width - ARROW_ROOM, self.width / 2.0, -4.0];
        div().h(px(CHIPS)).flex_none().flex().items_start().child(self.strip.view(
            "related-chips",
            line,
            size,
            window,
            cx,
        ))
    }

    // On its own, it loads the next page once it's within a screen of the visible part of the page.
    fn render_end(&self, theme: &Theme, cx: &Context<Self>) -> Div {
        let end = div().h(px(END)).flex().items_center().justify_center();
        if self.load.is_some() {
            return end.child(spinner(theme));
        }
        if self.has_failed {
            return end.child(failure("Related videos didn't load.", theme, cx, Self::load_more));
        }
        if !self.is_endless || self.hidden_pages >= MAX_HIDDEN_PAGES {
            return end.items_start().pt_2().child(show_more(theme, cx));
        }
        let this = cx.weak_entity();
        end.child(canvas(
            move |bounds, window, cx| {
                let visible = window.content_mask().bounds;
                if bounds.top() < visible.bottom() + visible.size.height {
                    window.defer(cx, move |_, cx| {
                        let _ = this.update(cx, |this, cx| this.load_more(cx));
                    });
                }
            },
            |_, _, _, _| {},
        ))
    }
}

impl Render for RelatedView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(grid) = self.grid {
            return self.render_grid(grid, cx);
        }
        let theme = cx.global::<Theme>();
        let this = cx.entity();
        let rows = canvas(
            move |bounds, window, cx| this.update(cx, |this, cx| this.place(bounds, window, cx)),
            |_, mut rows, window, cx| rows.iter_mut().for_each(|row| row.paint(window, cx)),
        );
        div()
            .size_full()
            .flex()
            .flex_col()
            .when(!self.chips.is_empty(), |view| view.child(self.render_chips(theme, window, cx)))
            .child(
                div()
                    .h(px(self.rows.len() as f32 * ROW))
                    .flex_none()
                    .when(self.is_replacing, |rows| rows.opacity(0.4))
                    .child(rows.size_full()),
            )
            .when(self.has_end(), |view| view.child(self.render_end(theme, cx)))
    }
}

fn row_spot(index: usize) -> TextSpot {
    TextSpot { part: ROWS, row: index as u64 }
}

fn render_row(index: usize, card: &CardView, theme: &Theme, cx: &Context<RelatedView>) -> Stateful<Div> {
    let subject = card.subject();
    if let Some((state, gone)) = subject.state().and_then(|state| Some((state, state.gone()?))) {
        return div().id(("related", index)).size_full().child(gone_card(state, &gone, theme, cx).size_full());
    }
    let line = |text: &SharedString| div().truncate().child(text.clone()).into_any_element();
    let ((title, image), thumbnail, channel, details) = match card {
        CardView::Video(video) => {
            (video.look(cx), &video.thumbnail, video.owner_line(theme, cx), video.details_line(theme, cx))
        }
        CardView::Playlist(playlist) => (
            (playlist.title.clone(), playlist.thumbnail.image.clone().filter(|_| !hides(Part::Thumbnails, cx))),
            &playlist.thumbnail,
            playlist.channel.as_ref().map(|name| channel_name(name, playlist.channel_id.as_ref(), false, theme, cx)),
            playlist.details.as_ref().map(line),
        ),
        CardView::Short(short) => {
            ((short.label(cx), short.picture(cx)), &short.thumbnail, None, short.visible_details(cx).map(line))
        }
        CardView::Channel(channel) => {
            return card_frame(("related", index), &subject, Margin::NEAR, theme, cx).child(line(&channel.label(cx)));
        }
        CardView::Game(game) => {
            return card_frame(("related", index), &subject, Margin::NEAR, theme, cx).child(line(&game.name));
        }
        CardView::Post(post) => {
            return card_frame(("related", index), &subject, Margin::NEAR, theme, cx)
                .child(line(&post.author_label(cx)));
        }
    };
    let frame = card_frame(("related", index), &subject, Margin::NEAR, theme, cx);
    let (frame, layer) = match subject.state() {
        Some(state) => (hovering(frame, state, true, cx), hover_layer(state, image.as_ref(), cx)),
        None => (frame, None),
    };
    frame
        .size_full()
        .flex()
        .gap_3()
        .child(thumbnail.view_of(image, THUMBNAIL, THUMBNAIL / VIDEO_ASPECT, theme).children(layer))
        .child(
            beside_title(div(), &title)
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .text_size(px(12.0))
                .line_height(px(20.0))
                .text_color(theme.text_secondary)
                .child(
                    div()
                        .w_full()
                        .mb(px(2.0))
                        .line_clamp(3)
                        .text_ellipsis()
                        .text_size(px(14.0))
                        .line_height(px(20.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.text)
                        .child(title),
                )
                .children(channel)
                .children(details),
        )
        .child(
            // It lies on the title, as the text gets the whole width.
            div()
                .absolute()
                .top(px(-4.0))
                .right(px(-4.0))
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .rounded_full()
                        .bg(theme.page())
                        .invisible()
                        .group_hover(GROUP, |style| style.visible())
                        .child(div().size_full().rounded_full().bg(Hsla::from(theme.chip).opacity(0.5))),
                )
                .child(more_button(&subject, theme, cx)),
        )
}

// The same rows without anything on them.
pub fn placeholder(height: f32, theme: &Theme) -> Div {
    let picture = THUMBNAIL / VIDEO_ASPECT;
    let rows = (0..).map(|row| row as f32 * ROW).take_while(|top| *top < height).map(|_| {
        div()
            .flex_none()
            .h(px(ROW - ROW_GAP))
            .flex()
            .gap_3()
            .child(block(THUMBNAIL, picture, SMALL_RADIUS, theme))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(bar(0.95, 14.0, 20.0, theme))
                    .child(bar(0.6, 14.0, 22.0, theme))
                    .child(bar(0.5, 12.0, 20.0, theme)),
            )
    });
    let line = div().w_full().flex_none().h(px(CHIPS)).overflow_hidden().child(chips(theme));
    div().w_full().child(line).child(div().flex().flex_col().gap(px(ROW_GAP)).children(rows))
}

fn show_more(theme: &Theme, cx: &Context<RelatedView>) -> Stateful<Div> {
    outlined("more-related", theme)
        .w_full()
        .justify_center()
        .text_color(theme.link)
        .child(word(Word::ShowMore, cx))
        .on_click(cx.listener(|this, _, _, cx| this.go_on(cx)))
}
