use std::mem::take;
use std::ops::Range;
use std::rc::Rc;
use std::time::Duration;

use anyhow::Result;
use ferristube_backend::{Word, word};
use ferristube_innertube::{Chapter, TranscriptLine};
use ferristube_ui::TranscriptRow;
use gpui::prelude::*;
use gpui::{
    Animation, AnimationExt, AnyElement, App, ClipboardItem, Context, Div, Entity, EventEmitter, FocusHandle,
    Focusable, FontWeight, HighlightStyle, ImageSource, KeyDownEvent, ListAlignment, ListState, MouseButton, ObjectFit,
    ScrollHandle, SharedString, Stateful, StyledText, Subscription, Task, TextSpot, Transformation, Window, div, img,
    list, percentage, px,
};
use log::Level;

use super::find::row_at_top;
use super::hold_page;
use crate::autoscroll::Scroller;
use crate::backend::{Backend, unless_offline};
use crate::buttons::pill;
use crate::find::Texts;
use crate::fonts::Headline;
use crate::form::focusable;
use crate::icons::Icon;
use crate::images::picture;
use crate::info_cards::InfoCards;
use crate::motion::Presence;
use crate::navigation::PageEvent;
use crate::text_input::{Edited, TextInput};
use crate::theme::Theme;
use crate::tooltip::tooltip;

const HEADER: f32 = 56.0;
pub(super) const ROWS: &str = "side-panel";
const COPIED_TIME: Duration = Duration::from_secs(2);

pub enum SideEvent {
    // In seconds.
    Seek(f64),
    // The chapter that starts there, or no longer.
    Repeat(f64),
}

// Chapters, the transcript or the channel's cards, beside the video.
pub struct SidePanel {
    backend: Backend,
    content: Content,
    presence: Presence,
    list: ListState,
    scroll: ScrollHandle,
    close: FocusHandle,
    is_focus_wanted: bool,
    // The start of the chapter that the player repeats.
    repeated: Option<f64>,
    search: Entity<TextInput>,
    // The text field can't be a stop for Tab itself, so an empty element before it stands in for it.
    search_stop: FocusHandle,
    copied: Option<Copied>,
    hides_times: bool,
    _edits: Subscription,
    pub height: f32,
    // Set while it stands right next to the player, at the edge of the window.
    pub width_beside: Option<f32>,
}

struct Copied {
    has_times: bool,
    _timer: Task<()>,
}

enum Content {
    Closed,
    Chapters(Vec<ChapterRow>),
    Transcript { params: String, state: Transcript },
    Cards(Rc<InfoCards>),
}

enum Transcript {
    Loading { _load: Task<()> },
    Failed,
    Ready { lines: Vec<TranscriptRow>, found: Vec<Found> },
}

// A line on screen, with the part that was searched for.
struct Found {
    line: usize,
    part: Option<Range<usize>>,
}

#[derive(Clone)]
pub struct ChapterRow {
    pub title: SharedString,
    pub time: SharedString,
    pub start: f64,
    pub thumbnail: Option<ImageSource>,
}

impl From<Chapter> for ChapterRow {
    fn from(chapter: Chapter) -> Self {
        Self {
            title: chapter.title.into(),
            time: chapter.time.into(),
            start: chapter.start,
            thumbnail: chapter.thumbnail.map(picture),
        }
    }
}

impl EventEmitter<SideEvent> for SidePanel {}
impl EventEmitter<PageEvent> for SidePanel {}

impl SidePanel {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| TextInput::new("Search transcript", cx));
        let edits = cx.subscribe(&search, |this, _, _: &Edited, cx| this.update_found(cx));
        Self {
            backend: cx.global::<Backend>().clone(),
            content: Content::Closed,
            presence: Presence::panel(),
            list: ListState::new(0, ListAlignment::Top, px(300.0)),
            scroll: ScrollHandle::new(),
            close: cx.focus_handle(),
            is_focus_wanted: false,
            repeated: None,
            search,
            search_stop: cx.focus_handle().tab_index(0).tab_stop(true),
            copied: None,
            hides_times: false,
            _edits: edits,
            height: 0.0,
            width_beside: None,
        }
    }

    pub fn is_open(&self) -> bool {
        !matches!(self.content, Content::Closed) && self.presence.is_there()
    }

    pub fn has_cards(&self) -> bool {
        matches!(self.content, Content::Cards(_)) && self.presence.is_shown()
    }

    // Also while it closes.
    pub fn is_about_cards(&self) -> bool {
        matches!(self.content, Content::Cards(_)) && self.presence.is_there()
    }

    pub fn show_cards(&mut self, cards: Rc<InfoCards>, takes_focus: bool, cx: &mut Context<Self>) {
        self.scroll = ScrollHandle::new();
        self.content = Content::Cards(cards);
        self.is_focus_wanted = takes_focus;
        self.presence.set(true);
        cx.notify();
    }

    pub fn close(&mut self, cx: &mut Context<Self>) {
        if !self.presence.is_shown() || cx.reduce_motion() {
            self.content = Content::Closed;
        }
        self.presence.set(false);
        cx.notify();
    }

    pub fn show_repeated(&mut self, repeated: Option<f64>, cx: &mut Context<Self>) {
        if self.repeated != repeated {
            self.repeated = repeated;
            cx.notify();
        }
    }

    pub fn show_chapters(&mut self, chapters: Vec<ChapterRow>, cx: &mut Context<Self>) {
        self.list.reset(chapters.len());
        self.content = Content::Chapters(chapters);
        self.presence.set(true);
        cx.notify();
    }

    pub fn show_transcript(&mut self, params: String, cx: &mut Context<Self>) {
        self.list.reset(0);
        self.copied = None;
        self.search.update(cx, |search, cx| search.set_text("", cx));
        let lines = self.backend.run({
            let (youtube, params) = (self.backend.youtube.clone(), params.clone());
            async move { youtube.transcript(&params).await }
        });
        let load = cx.spawn(async move |this, cx| {
            let lines = lines.await;
            let _ = this.update(cx, |this, cx| this.receive(lines, cx));
        });
        self.content = Content::Transcript { params, state: Transcript::Loading { _load: load } };
        self.presence.set(true);
        cx.notify();
    }

    fn receive(&mut self, lines: Result<Vec<TranscriptLine>>, cx: &mut Context<Self>) {
        let Content::Transcript { state, .. } = &mut self.content else { return };
        *state = match lines {
            Ok(lines) => Transcript::Ready { lines: lines.into_iter().map(Into::into).collect(), found: Vec::new() },
            Err(error) => {
                log::log!(unless_offline(&error, Level::Error), "the transcript didn't load: {error:#}");
                Transcript::Failed
            }
        };
        self.update_found(cx);
    }

    fn update_found(&mut self, cx: &mut Context<Self>) {
        let Content::Transcript { state: Transcript::Ready { lines, found }, .. } = &mut self.content else {
            return cx.notify();
        };
        let words = self.search.read(cx).text().trim().to_lowercase();
        found.clear();
        found.extend(lines.iter().enumerate().filter_map(|(line, row)| Some(Found { line, part: row.find(&words)? })));
        self.list.reset(found.len());
        cx.notify();
    }

    // The rows that show now: chapters, or the lines that the panel's own search has left.
    pub fn tell(&self, texts: &mut Texts) {
        match &self.content {
            Content::Chapters(chapters) => {
                let chapters = chapters.iter().enumerate();
                chapters.for_each(|(index, chapter)| texts.add(ROWS, index as u64, &chapter.title));
            }
            Content::Transcript { state: Transcript::Ready { lines, found }, .. } => {
                for (index, found) in found.iter().enumerate() {
                    lines.get(found.line).iter().for_each(|line| texts.add(ROWS, index as u64, &line.text));
                }
            }
            _ => {}
        }
    }

    pub fn find_scroller(&self) -> Scroller {
        Scroller::List(self.list.clone())
    }

    pub fn show_row(&mut self, row: usize, cx: &mut Context<Self>) {
        self.list.scroll_to(row_at_top(row));
        cx.notify();
    }

    fn clear_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search.update(cx, |search, cx| search.set_text("", cx));
        window.focus(&self.search.focus_handle(cx), cx);
        self.update_found(cx);
    }

    // All of it, whatever the search has found.
    fn written(&self, has_times: bool) -> Option<String> {
        let Content::Transcript { state: Transcript::Ready { lines, .. }, .. } = &self.content else { return None };
        let mut text = String::new();
        for line in lines {
            if has_times {
                text.push_str(&line.time);
                text.push(' ');
            }
            text.push_str(&line.text);
            text.push('\n');
        }
        Some(text)
    }

    fn copy(&mut self, has_times: bool, cx: &mut Context<Self>) {
        let Some(text) = self.written(has_times) else { return };
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        let timer = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(COPIED_TIME).await;
            let _ = this.update(cx, |this, cx| {
                this.copied = None;
                cx.notify();
            });
        });
        self.copied = Some(Copied { has_times, _timer: timer });
        cx.notify();
    }

    // The focus goes back to the player once this is gone.
    fn on_cards_key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" {
            self.close(cx);
            cx.stop_propagation();
        }
    }

    fn on_search_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let modifiers = event.keystroke.modifiers;
        match event.keystroke.key.as_str() {
            "escape" if !self.search.read(cx).text().is_empty() => self.clear_search(window, cx),
            "tab" if !modifiers.control && !modifiers.alt => {
                window.focus(&self.search_stop, cx);
                if modifiers.shift {
                    window.focus_prev(cx);
                } else {
                    window.focus_next(cx);
                }
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    fn render_repeat(&self, index: usize, start: f64, theme: &Theme, cx: &Context<Self>) -> Stateful<Div> {
        let is_repeated = self.repeated == Some(start);
        let label = word(if is_repeated { Word::RepeatIsOn } else { Word::RepeatIsOff }, cx);
        let (hover, colour) = (theme.chip_hover, if is_repeated { theme.link } else { theme.text });
        focusable(("repeat-chapter", index), theme)
            .size(px(40.0))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .hover(move |style| style.bg(hover))
            .tooltip(tooltip(label.clone()))
            .aria_label(label)
            .child(Icon::Loop.view(24.0, colour))
            .on_click(cx.listener(move |_, _, _, cx| {
                cx.stop_propagation();
                cx.emit(SideEvent::Repeat(start));
            }))
    }

    fn render_row(&self, index: usize, cx: &Context<Self>) -> Option<AnyElement> {
        let theme = cx.global::<Theme>();
        let (hover, pressed) = (theme.chip, theme.chip_hover);
        let row = |start: f64| {
            div()
                .id(index)
                .text_spot(TextSpot { part: ROWS, row: index as u64 })
                .w_full()
                .flex()
                .px_4()
                .cursor_pointer()
                .hover(move |style| style.bg(hover))
                .active(move |style| style.bg(pressed))
                .on_click(cx.listener(move |_, _, _, cx| cx.emit(SideEvent::Seek(start))))
        };
        let row = match &self.content {
            Content::Chapters(chapters) => {
                let chapter = chapters.get(index)?;
                let picture = chapter.thumbnail.clone();
                row(chapter.start)
                    .items_center()
                    .gap_4()
                    .py_2()
                    .child(div().w(px(100.0)).h(px(56.0)).flex_none().rounded(px(8.0)).bg(theme.chip).children(
                        picture.map(|source| img(source).size_full().rounded(px(8.0)).object_fit(ObjectFit::Cover)),
                    ))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .items_start()
                            .gap_1()
                            .child(
                                div()
                                    .w_full()
                                    .line_clamp(2)
                                    .text_ellipsis()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(chapter.title.clone()),
                            )
                            .child(time(chapter.time.clone(), theme)),
                    )
                    .child(self.render_repeat(index, chapter.start, theme, cx))
            }
            Content::Transcript { state: Transcript::Ready { lines, found }, .. } => {
                let Found { line, part } = found.get(index)?;
                let line = lines.get(*line)?;
                let mark =
                    HighlightStyle { background_color: Some(theme.link.opacity(0.35).into()), ..Default::default() };
                let marks = part.clone().map(|part| (part, mark));
                row(line.start)
                    .selectable(true)
                    .gap_3()
                    .py(px(6.0))
                    .when(!self.hides_times, |row| {
                        row.child(
                            div()
                                .w(px(64.0))
                                .flex_none()
                                .flex()
                                .items_start()
                                .justify_end()
                                .child(time(line.time.clone(), theme)),
                        )
                    })
                    .child(div().flex_1().min_w_0().child(StyledText::new(line.text.clone()).with_highlights(marks)))
            }
            _ => return None,
        };
        Some(row.into_any_element())
    }

    fn render_message(&self, state: &Transcript, theme: &Theme, cx: &Context<Self>) -> Option<Div> {
        let body = div().flex_1().flex().flex_col().items_center().justify_center().gap_3();
        match state {
            Transcript::Ready { found, .. } => {
                found.is_empty().then(|| body.text_color(theme.text_secondary).child("No lines found"))
            }
            Transcript::Loading { .. } => {
                Some(body.child(Icon::Spinner.view(32.0, theme.text_secondary).with_animation(
                    "transcript-spinner",
                    Animation::new(Duration::from_millis(900)).repeat(),
                    |icon, turn| icon.with_transformation(Transformation::rotate(percentage(turn))),
                )))
            }
            Transcript::Failed => {
                Some(body.text_color(theme.text_secondary).child("The transcript didn't load.").child(
                    pill("retry-transcript", theme).child("Try again").on_click(cx.listener(|this, _, _, cx| {
                        if let Content::Transcript { params, .. } = &this.content {
                            this.show_transcript(params.clone(), cx);
                        }
                    })),
                ))
            }
        }
    }
}

impl SidePanel {
    fn render_search(&self, theme: &Theme, window: &Window, cx: &Context<Self>) -> Div {
        let focus = self.search.focus_handle(cx);
        let border = if focus.is_focused(window) { theme.link } else { theme.outline };
        let has_text = !self.search.read(cx).text().is_empty();
        let hover = theme.chip;
        let field = div()
            .h(px(36.0))
            .pl_3()
            .pr_1()
            .flex()
            .items_center()
            .gap_2()
            .rounded_full()
            .border_1()
            .border_color(border)
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                window.focus(&focus, cx);
                window.prevent_default();
            })
            .on_key_down(cx.listener(Self::on_search_key))
            .child(div().track_focus(&self.search_stop))
            .child(Icon::Search.view(20.0, theme.text_secondary))
            .child(div().flex_1().min_w_0().h_full().child(self.search.clone()))
            .when(has_text, |field| {
                field.child(
                    div()
                        .id("clear-transcript-search")
                        .size(px(28.0))
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .cursor_pointer()
                        .hover(move |style| style.bg(hover))
                        .tooltip(tooltip(word(Word::ClearSearch, cx)))
                        .child(Icon::Close.view(18.0, theme.text))
                        .on_click(cx.listener(|this, _, window, cx| this.clear_search(window, cx))),
                )
            });
        div().flex_none().px_3().py_2().child(field)
    }

    fn render_copy(&self, theme: &Theme, cx: &Context<Self>) -> Div {
        let hover = theme.chip;
        let base = |id, icon: Icon, label: &'static str| {
            focusable(id, theme)
                .h(px(36.0))
                .px_2()
                .flex()
                .items_center()
                .gap_2()
                .rounded_full()
                .font_weight(FontWeight::MEDIUM)
                .hover(move |style| style.bg(hover))
                .child(icon.view(18.0, theme.text))
                .child(label)
        };
        let button = |id, label: &'static str, has_times| {
            let is_copied = self.copied.as_ref().is_some_and(|copied| copied.has_times == has_times);
            let (icon, label) = if is_copied { (Icon::Check, "Copied") } else { (Icon::Copy, label) };
            base(id, icon, label).on_click(cx.listener(move |this, _, _, cx| this.copy(has_times, cx)))
        };
        let times = if self.hides_times { "Show times" } else { "Hide times" };
        let times = base("toggle-times", Icon::WatchLater, times).on_click(cx.listener(|this, _, _, cx| {
            this.hides_times = !this.hides_times;
            // Without them, the lines have other heights.
            this.list.remeasure();
            cx.notify();
        }));
        div()
            .flex_none()
            .px_2()
            .py_1()
            .flex()
            .flex_wrap()
            .border_t_1()
            .border_color(theme.outline)
            .child(times)
            .child(button("copy-times", "Copy with times", true))
            .child(button("copy-text", "Copy without times", false))
    }
}

impl Render for SidePanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(look) = self.presence.look(cx) else {
            // The page still has room for it.
            window.request_animation_frame();
            return div();
        };
        look.follow(window);
        if self.search_stop.is_focused(window) {
            let search = self.search.focus_handle(cx);
            window.defer(cx, move |window, cx| window.focus(&search, cx));
        }
        if take(&mut self.is_focus_wanted) {
            window.focus(&self.close, cx);
        }
        let theme = cx.global::<Theme>();
        let is_transcript = matches!(&self.content, Content::Transcript { state: Transcript::Ready { .. }, .. });
        let (title, message) = match &self.content {
            Content::Closed => return div(),
            Content::Chapters(_) => (word(Word::Chapters, cx), None),
            Content::Transcript { state, .. } => (word(Word::Transcript, cx), self.render_message(state, theme, cx)),
            Content::Cards(cards) => (cards.title().cloned().unwrap_or_default(), None),
        };
        let cards = match &self.content {
            Content::Cards(cards) => {
                let rows = div().p_4().flex().flex_col().gap_4().children(cards.rows(theme, cx));
                Some(div().id("cards").flex_1().min_h_0().overflow_y_scroll().track_scroll(&self.scroll).child(rows))
            }
            _ => None,
        };
        let (hover, pressed) = (theme.chip, theme.chip_hover);
        let has_rows = message.is_none() && cards.is_none();
        let this = cx.weak_entity();
        let rows = move |index: usize, _: &mut Window, cx: &mut App| {
            let row = this.update(cx, |this, cx| this.render_row(index, cx)).ok().flatten();
            row.unwrap_or_else(|| div().into_any_element())
        };
        let frame = div().opacity(look.value).border_color(theme.outline).overflow_hidden();
        let frame = match self.width_beside {
            Some(width) => frame.w(px(width * look.value)).h(px(self.height)).bg(theme.page()),
            None => frame.w_full().h(px(self.height * look.value)).rounded(px(12.0)).border_1(),
        };
        // As tall as it gets, so the rows aren't laid out again on the way.
        let panel = div()
            .text_area(title.clone())
            .flex()
            .flex_col()
            .map(|panel| match self.width_beside {
                Some(width) => panel.w(px(width)),
                None => panel.w_full(),
            })
            .h(px(self.height - 2.0))
            .on_scroll({
                let (list, scroll) = (self.list.clone(), cards.is_some().then(|| self.scroll.clone()));
                move |event, window, cx| {
                    let (scrolled, max) = match &scroll {
                        Some(scroll) => (-scroll.offset().y, scroll.max_offset().y),
                        None => (-list.scroll_px_offset_for_scrollbar().y, list.max_offset_for_scrollbar().y),
                    };
                    hold_page(event, scrolled, max, window, cx);
                }
            })
            .when(cards.is_some(), |panel| panel.on_key_down(cx.listener(Self::on_cards_key)))
            .text_size(px(14.0))
            .line_height(px(20.0))
            .child(
                div()
                    .h(px(HEADER))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_between()
                    .pl_4()
                    .pr_2()
                    .border_b_1()
                    .border_color(theme.outline)
                    .child(div().flex_1().min_w_0().truncate().text_size(px(20.0)).headline().child(title))
                    .child(
                        focusable("close-panel", theme)
                            .track_focus(&self.close)
                            .aria_label(word(Word::Close, cx))
                            .size(px(40.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .hover(move |style| style.bg(hover))
                            .active(move |style| style.bg(pressed))
                            .child(Icon::Close.view(24.0, theme.text))
                            .on_click(cx.listener(|this, _, _, cx| this.close(cx))),
                    ),
            )
            .when(is_transcript, |panel| panel.child(self.render_search(theme, window, cx)))
            .children(message)
            .children(cards)
            .when(has_rows, |panel| {
                panel.child(list(self.list.clone(), rows).with_selectable_rows().flex_1().min_h_0().w_full())
            })
            .when(is_transcript, |panel| panel.child(self.render_copy(theme, cx)));
        frame.child(panel)
    }
}

pub fn time(time: SharedString, theme: &Theme) -> Div {
    div()
        .px_1()
        .rounded(px(4.0))
        .bg(theme.chip)
        .text_color(theme.link)
        .text_size(px(12.0))
        .line_height(px(18.0))
        .font_weight(FontWeight::MEDIUM)
        .child(time)
}
