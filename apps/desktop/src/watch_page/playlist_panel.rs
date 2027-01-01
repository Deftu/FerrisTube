use std::mem::take;
use std::ops::Range;

use ferristube_backend::{Word, word};
use ferristube_innertube::PlaylistPanel;
use ferristube_streamer::Cover;
use gpui::prelude::*;
use gpui::{
    AnyElement, App, ClickEvent, Context, Div, EventEmitter, FontWeight, KeyDownEvent, MouseButton, Pixels,
    ScrollStrategy, SharedString, Stateful, Subscription, TextSpot, UniformListScrollHandle, Window, div, px,
    uniform_list,
};

use super::hold_page;
use crate::autoscroll::Scroller;
use crate::card_margin::Margin;
use crate::cards::{Subject, VIDEO_ASPECT, VideoCard, card_frame, channel_name, more_button};
use crate::extensions::Extensions;
use crate::find::{Texts, tell_video};
use crate::fonts::Headline;
use crate::form::focusable;
use crate::icons::Icon;
use crate::navigation::{PageEvent, Place};
use crate::streamer::{Streamer, covers, small_cover};
use crate::theme::Theme;
use crate::tooltip::tooltip;

pub(super) const ROW: f32 = 68.0;
const THUMBNAIL: f32 = 100.0;
pub(super) const HEADER: f32 = 108.0;
const HEADER_WITHOUT_BUTTONS: f32 = 72.0;
pub(super) const LIST_PADDING: f32 = 6.0;
const CLOSE: Pixels = px(40.0);
pub(super) const ROWS: &str = "playing-playlist";

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Repeat {
    Off,
    Playlist,
    Video,
}

// The playlist that the video plays in. Stays as it is while its videos change.
pub struct PlaylistView {
    shown: Option<Shown>,
    // In `Shown::rows`.
    current: Option<usize>,
    position: SharedString,
    is_open: bool,
    repeat: Repeat,
    is_shuffled: bool,
    scroll: UniformListScrollHandle,
    pub max_height: f32,
    // In a panel that has its own frame and close button.
    pub is_in_full_screen: bool,
    // Until the next frame, for the focus that one of them may have.
    replaced: Vec<Row>,
    // The person wants to see it though Streamer mode covers it.
    pub is_uncovered: bool,
    _brandings: Subscription,
}

struct Shown {
    id: SharedString,
    title: SharedString,
    label: SharedString,
    owner: Option<SharedString>,
    owner_id: Option<SharedString>,
    total: Option<u32>,
    first: u32,
    rows: Vec<Row>,
    can_loop: bool,
    can_shuffle: bool,
}

struct Row {
    video: VideoCard,
    subject: Subject,
    number: SharedString,
}

impl EventEmitter<PageEvent> for PlaylistView {}

impl PlaylistView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            shown: None,
            current: None,
            position: SharedString::default(),
            is_open: true,
            repeat: Repeat::Off,
            is_shuffled: false,
            scroll: UniformListScrollHandle::new(),
            max_height: 0.0,
            is_in_full_screen: false,
            replaced: Vec::new(),
            is_uncovered: false,
            _brandings: Extensions::redraw_with_brandings(cx),
        }
    }

    pub fn is_open(&self) -> bool {
        self.shown.is_some()
    }

    // For what opens it.
    pub fn label(&self, cx: &App) -> Option<SharedString> {
        let shown = self.shown.as_ref()?;
        Some(if self.is_covered(shown, cx) { "Playlist".into() } else { shown.label.clone() })
    }

    fn has_rows(&self) -> bool {
        self.is_open || self.is_in_full_screen
    }

    pub fn tell(&self, texts: &mut Texts, cx: &App) {
        let shown = self.shown.as_ref().filter(|shown| self.has_rows() && !self.is_covered(shown, cx));
        for (index, row) in shown.iter().flat_map(|shown| shown.rows.iter().enumerate()) {
            tell_video(&row.video, row_spot(index), texts, cx);
        }
    }

    pub fn find_scroller(&self) -> Scroller {
        Scroller::Page(self.scroll.0.borrow().base_handle.clone())
    }

    pub fn show_row(&mut self, row: usize, cx: &mut Context<Self>) {
        self.scroll.scroll_to_item(row, ScrollStrategy::Center);
        cx.notify();
    }

    pub fn reveal_current(&mut self, cx: &mut Context<Self>) {
        if let Some(current) = self.current {
            self.scroll.scroll_to_item(current, ScrollStrategy::Nearest);
            cx.notify();
        }
    }

    // Returns false if there is no row to see.
    pub fn focus_current(&self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let is_seen = self.has_rows() && self.shown.as_ref().is_some_and(|shown| !self.is_covered(shown, cx));
        if is_seen {
            self.focus_row(self.current.unwrap_or(0), window, cx);
        }
        is_seen
    }

    fn focus_row(&self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = self.shown.as_ref().and_then(|shown| shown.rows.get(index)) else { return };
        self.scroll.scroll_to_item(index, ScrollStrategy::Nearest);
        window.focus(row.video.state.focus(cx), cx);
        cx.notify();
    }

    // Tab only gets to the rows that are drawn.
    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(shown) = self.shown.as_ref().filter(|_| !event.keystroke.modifiers.modified()) else { return };
        let Some(focus) = window.focused(cx) else { return };
        let Some(focused) = shown.rows.iter().position(|row| row.video.state.has_focus(&focus)) else { return };
        let last = shown.rows.len() - 1;
        let index = match event.keystroke.key.as_str() {
            "up" => focused.saturating_sub(1),
            "down" => (focused + 1).min(last),
            "home" => 0,
            "end" => last,
            _ => return,
        };
        self.focus_row(index, window, cx);
        cx.stop_propagation();
    }

    pub fn repeat(&self) -> Repeat {
        self.repeat
    }

    pub fn is_shuffled(&self) -> bool {
        self.is_shuffled
    }

    pub fn set_order(&mut self, repeat: Repeat, is_shuffled: bool) {
        (self.repeat, self.is_shuffled) = (repeat, is_shuffled);
    }

    pub fn shuffle(&mut self) {
        self.is_shuffled = true;
    }

    // Marks the video that is about to load, or closes the panel if it isn't for this playlist.
    pub fn go_to(&mut self, playlist: Option<&str>, video_id: &str, cx: &mut Context<Self>) {
        if self.shown.as_ref().is_some_and(|shown| playlist == Some(&*shown.id)) {
            self.select(video_id);
        } else {
            self.shown = None;
            self.current = None;
            self.repeat = Repeat::Off;
            self.is_shuffled = false;
            self.is_open = true;
        }
        cx.notify();
    }

    pub fn set(&mut self, panel: Option<PlaylistPanel>, video_id: &str, cx: &mut Context<Self>) {
        let Some(panel) = panel.filter(|panel| !panel.videos.is_empty()) else {
            self.shown = None;
            cx.notify();
            return;
        };
        let is_new = self.shown.as_ref().is_none_or(|shown| *shown.id != *panel.id || shown.first != panel.first);
        self.replaced = self.shown.replace(Shown::new(panel)).map_or_else(Vec::new, |shown| shown.rows);
        self.select(video_id);
        if is_new && let Some(current) = self.current {
            self.scroll.scroll_to_item_strict(current, ScrollStrategy::Top);
        }
        cx.notify();
    }

    fn select(&mut self, video_id: &str) {
        let Some(shown) = &self.shown else { return };
        let is_it = |row: &Row| row.video.video_id == video_id;
        // The same video can be in a playlist more than once, so the nearest one that follows counts.
        let after = self.current.unwrap_or(0);
        let following = shown.rows.iter().skip(after).position(is_it).map(|distance| after + distance);
        self.current = following.or_else(|| shown.rows.iter().position(is_it));
        self.position = match (self.current, shown.total) {
            (Some(current), Some(total)) => format!("{} / {total}", shown.first as usize + current + 1).into(),
            (None, Some(total)) => format!("{total} videos").into(),
            (_, None) => SharedString::default(),
        };
        if let Some(current) = self.current {
            self.scroll.scroll_to_item(current, ScrollStrategy::Nearest);
        }
    }

    // The video below the current one, for while YouTube hasn't answered yet.
    pub fn following(&self) -> Option<Place> {
        let row = self.shown.as_ref()?.rows.get(self.current? + 1)?;
        (!self.is_shuffled).then(|| row.subject.place())
    }

    // YouTube says what comes next, but what came before only while the playlist loops.
    pub fn previous(&self) -> Option<Place> {
        let rows = &self.shown.as_ref()?.rows;
        let row = match self.current? {
            0 if self.repeat == Repeat::Playlist => rows.last(),
            current => rows.get(current.checked_sub(1)?),
        }?;
        (!self.is_shuffled).then(|| row.subject.place())
    }

    // Whether it's a list of the person's own. Nothing here says who else can see it.
    fn is_covered(&self, shown: &Shown, cx: &App) -> bool {
        let me = cx.global::<Streamer>().me();
        let is_by_me = || match (&shown.owner_id, &shown.owner) {
            (Some(id), _) => me.has_channel(id),
            (None, Some(name)) => me.has_name(name),
            _ => false,
        };
        covers(Cover::Pages, cx) && !self.is_uncovered && (matches!(&*shown.id, "WL" | "LL") || is_by_me())
    }

    fn height(&self) -> f32 {
        let header = self.shown.as_ref().map_or(0.0, Shown::header_height);
        self.whole_height().min(self.max_height.max(header))
    }

    pub fn whole_height(&self) -> f32 {
        let rows = self.shown.as_ref().filter(|_| self.has_rows()).map_or(0, |shown| shown.rows.len());
        let list = if rows == 0 { 0.0 } else { rows as f32 * ROW + 2.0 * LIST_PADDING };
        self.shown.as_ref().map_or(0.0, Shown::header_height) + list
    }

    fn render_rows(&self, range: Range<usize>, cx: &Context<Self>) -> Vec<AnyElement> {
        let theme = cx.global::<Theme>();
        let rows = self.shown.as_ref().map_or(&[][..], |shown| &shown.rows);
        let render = |index: usize| {
            let row = rows.get(index)?;
            Some(render_row(index, row, self.current == Some(index), theme, cx).into_any_element())
        };
        range.filter_map(render).collect()
    }

    fn render_header(&self, shown: &Shown, theme: &Theme, cx: &Context<Self>) -> Div {
        // A mix has no page of its own.
        let page = shown.total.is_some().then(|| Place::Playlist(shown.id.to_string()));
        let title = div()
            .id("playlist-title")
            .truncate()
            .text_size(px(18.0))
            .line_height(px(26.0))
            .headline()
            .when_some(page, |title, page| {
                title.cursor_pointer().on_click(cx.listener(move |_, _, _, cx| cx.emit(PageEvent::Go(page.clone()))))
            })
            .child(shown.title.clone());
        let following = self
            .current
            .and_then(|current| shown.rows.get(current + 1))
            .filter(|_| !self.has_rows() && !self.is_shuffled);
        let owner = shown.owner.as_ref().map(|name| channel_name(name, shown.owner_id.as_ref(), false, theme, cx));
        let line = div()
            .flex()
            .min_w_0()
            .gap_1()
            .text_size(px(12.0))
            .line_height(px(18.0))
            .text_color(theme.text_secondary)
            .map(|line| match following {
                Some(next) => line
                    .child(
                        div()
                            .text_color(theme.text)
                            .font_weight(FontWeight::MEDIUM)
                            .child(format!("{}:", word(Word::Next, cx))),
                    )
                    .child(div().truncate().child(next.video.look(cx).0)),
                None => line.children(owner).when(!self.position.is_empty(), |line| {
                    line.when(shown.owner.is_some(), |line| line.child("-")).child(self.position.clone())
                }),
            });
        let (repeat_icon, repeat_hint) = match self.repeat {
            Repeat::Off => (Icon::Loop, Word::LoopPlaylist),
            Repeat::Playlist => (Icon::Loop, Word::LoopVideo),
            Repeat::Video => (Icon::LoopOne, Word::LoopOff),
        };
        let buttons = div()
            .flex()
            .ml(px(-8.0))
            .h(px(40.0))
            .when(shown.can_loop, |buttons| {
                buttons.child(
                    button("loop", repeat_icon, word(repeat_hint, cx), self.repeat != Repeat::Off, theme).on_click(
                        cx.listener(|this, _, _, cx| {
                            this.repeat = match this.repeat {
                                Repeat::Off => Repeat::Playlist,
                                Repeat::Playlist => Repeat::Video,
                                Repeat::Video => Repeat::Off,
                            };
                            cx.notify();
                        }),
                    ),
                )
            })
            .when(shown.can_shuffle, |buttons| {
                buttons.child(
                    button("shuffle", Icon::Shuffle, word(Word::ShufflePlaylist, cx), self.is_shuffled, theme)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.is_shuffled = !this.is_shuffled;
                            let notice = if this.is_shuffled { Word::ShuffleIsOn } else { Word::ShuffleIsOff };
                            cx.emit(PageEvent::Notice(word(notice, cx)));
                            cx.notify();
                        })),
                )
            });
        let (fold_icon, fold_hint) =
            if self.is_open { (Icon::ExpandLess, "Collapse") } else { (Icon::ExpandMore, "Expand") };
        div()
            .h(px(shown.header_height()))
            .flex_none()
            .flex()
            .pl_4()
            .pr_2()
            .pt_3()
            .when(self.has_rows(), |header| header.border_b_1().border_color(theme.outline))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(title)
                    .child(line)
                    .when(shown.can_loop || shown.can_shuffle, |text| text.child(buttons)),
            )
            .child(match self.is_in_full_screen {
                true => room_for_close(),
                false => button("fold", fold_icon, fold_hint, true, theme)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.is_open = !this.is_open;
                        cx.notify();
                    }))
                    .into_any_element(),
            })
    }
}

impl Shown {
    fn header_height(&self) -> f32 {
        if self.can_loop || self.can_shuffle { HEADER } else { HEADER_WITHOUT_BUTTONS }
    }

    fn new(panel: PlaylistPanel) -> Self {
        let id = SharedString::from(panel.id);
        let row = |(number, video): (u32, _)| {
            let video = VideoCard::from(video).on_page();
            Row { subject: video.subject(Some(id.clone())), number: number.to_string().into(), video }
        };
        Self {
            label: format!("Playlist: {}", panel.title).into(),
            rows: (panel.first + 1..).zip(panel.videos).map(row).collect(),
            id: id.clone(),
            title: panel.title.into(),
            owner: panel.owner.map(Into::into),
            owner_id: panel.owner_id.map(Into::into),
            total: panel.total,
            first: panel.first,
            can_loop: panel.can_loop,
            can_shuffle: panel.can_shuffle,
        }
    }
}

impl Render for PlaylistView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let replaced = take(&mut self.replaced);
        // After a click, the keys go back to the player.
        if window.last_input_was_keyboard()
            && let Some(focus) = window.focused(cx)
            && replaced.iter().any(|row| row.video.state.has_focus(&focus))
        {
            self.focus_current(window, cx);
        }
        let theme = cx.global::<Theme>();
        let Some(shown) = &self.shown else { return div() };
        let framed = |panel: Div| match self.is_in_full_screen {
            true => panel,
            false => panel.rounded(px(12.0)).border_1().border_color(theme.outline),
        };
        if self.is_covered(shown, cx) {
            let text = "Streamer mode is on, so your playlist is covered.";
            let on_show = cx.listener(|this, _: &ClickEvent, _, cx| {
                this.is_uncovered = true;
                cx.notify();
            });
            return framed(div().w_full()).child(small_cover("show-playlist", text, theme, on_show));
        }
        let this = cx.weak_entity();
        let rows = move |range: Range<usize>, _: &mut Window, cx: &mut App| {
            this.update(cx, |this, cx| this.render_rows(range, cx)).unwrap_or_default()
        };
        div()
            .flex()
            .flex_col()
            .w_full()
            .h(px(self.height()))
            .map(framed)
            .overflow_hidden()
            .on_key_down(cx.listener(Self::on_key))
            .on_scroll({
                let list = self.scroll.0.borrow().base_handle.clone();
                move |event, window, cx| hold_page(event, -list.offset().y, list.max_offset().y, window, cx)
            })
            .child(self.render_header(shown, theme, cx))
            .when(self.has_rows(), |panel| {
                panel.child(
                    uniform_list("playlist-rows", shown.rows.len(), rows)
                        .track_scroll(&self.scroll)
                        .flex_1()
                        .min_h_0()
                        .py(px(LIST_PADDING)),
                )
            })
    }
}

fn row_spot(index: usize) -> TextSpot {
    TextSpot { part: ROWS, row: index as u64 }
}

fn render_row(index: usize, row: &Row, is_current: bool, theme: &Theme, cx: &Context<PlaylistView>) -> Div {
    let number = if is_current {
        Icon::Play.view(14.0, theme.text_secondary).into_any_element()
    } else {
        row.number.clone().into_any_element()
    };
    let card = card_frame(("playlist-video", index), &row.subject, Margin::NEAR, theme, cx).text_spot(row_spot(index));
    let card = fill_row(card, number, &row.video, theme, cx).child(more_button(&row.subject, theme, cx));
    div().w_full().h(px(ROW)).px_2().py(px(6.0)).when(is_current, |row| row.bg(theme.chip)).child(card)
}

// Everything of a row but the button at its end.
pub(super) fn fill_row<T: EventEmitter<PageEvent>>(
    row: Stateful<Div>,
    lead: AnyElement,
    video: &VideoCard,
    theme: &Theme,
    cx: &Context<T>,
) -> Stateful<Div> {
    let (title, image) = video.look(cx);
    row.size_full()
        .flex()
        .items_center()
        .gap_2()
        .child(
            div()
                .w(px(24.0))
                .flex_none()
                .flex()
                .justify_center()
                .text_size(px(12.0))
                .text_color(theme.text_secondary)
                .child(lead),
        )
        .child(video.thumbnail.view_of(image, THUMBNAIL, THUMBNAIL / VIDEO_ASPECT, theme))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .h(px(THUMBNAIL / VIDEO_ASPECT))
                .flex()
                .flex_col()
                .text_size(px(12.0))
                .line_height(px(16.0))
                .text_color(theme.text_secondary)
                .child(
                    div()
                        .line_clamp(2)
                        .text_ellipsis()
                        .text_size(px(14.0))
                        .line_height(px(20.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.text)
                        .child(title),
                )
                .children(
                    video.channel.as_ref().map(|name| channel_name(name, video.channel_id.as_ref(), false, theme, cx)),
                ),
        )
}

// Where the panel around it has its own button.
pub(super) fn room_for_close() -> AnyElement {
    div().flex_none().w(CLOSE).into_any_element()
}

pub(super) fn button(
    id: &'static str,
    icon: Icon,
    hint: impl Into<SharedString>,
    is_active: bool,
    theme: &Theme,
) -> Stateful<Div> {
    let hover = theme.chip;
    focusable(id, theme)
        // The keys stay with the player when the mouse clicks it.
        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
        .size(CLOSE)
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .hover(move |style| style.bg(hover))
        .tooltip(tooltip(hint))
        .child(icon.view(24.0, if is_active { theme.text } else { theme.text_secondary }))
}
