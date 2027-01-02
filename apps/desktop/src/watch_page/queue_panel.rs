use std::cell::Cell;
use std::collections::HashMap;
use std::mem::take;
use std::rc::Rc;

use ferristube_backend::{Word, word};
use ferristube_text as text;
use gpui::prelude::*;
use gpui::{
    App, Context, CursorStyle, Div, Entity, EventEmitter, FocusHandle, FontWeight, KeyDownEvent, MouseButton,
    MouseDownEvent, Pixels, Point, ScrollHandle, Stateful, Subscription, TextSpot, Window, div, point, px,
    transparent_black,
};

use super::hold_page;
use super::playlist_panel::{HEADER, LIST_PADDING, ROW, button, fill_row, room_for_close};
use crate::autoscroll::Scroller;
use crate::backend::Backend;
use crate::cards::VideoCard;
use crate::context_menu::ContextMenu;
use crate::extensions::Extensions;
use crate::find::{Texts, tell_video};
use crate::fonts::Headline;
use crate::icons::Icon;
use crate::motion::{GLIDE_TIME, SLIDE, Transition};
use crate::navigation::{PageEvent, Place};
use crate::playlist_form::PlaylistForm;
use crate::queue::Queue;
use crate::row_drag::{DragWatch, RowDrag};
use crate::scrollbar::scrollbar;
use crate::theme::Theme;
use crate::tooltip::tooltip;

pub(super) const ROWS: &str = "queue";

const BAR: f32 = 52.0;
// The top and the bottom one, together.
const BORDERS: f32 = 2.0;
// Rows drawn above and below the visible ones, because some of them are on their way.
const SPARE: f32 = 2.0;
const GROUP: &str = "queued";

// The queue, beside the video or below the miniplayer.
pub struct QueuePanel {
    queue: Entity<Queue>,
    save: Entity<PlaylistForm>,
    lines: Vec<Line>,
    drag: Option<RowDrag>,
    is_pressed: Rc<Cell<bool>>,
    scroll: ScrollHandle,
    pub focus: FocusHandle,
    // The player's, which gets the keys back.
    home: FocusHandle,
    // The row that the keys are about.
    focused: usize,
    // Has to come into sight in the next frame.
    wanted: Option<usize>,
    current: Option<usize>,
    room: Room,
    height: Transition,
    is_open: bool,
    is_open_in_mini: bool,
    _subscriptions: [Subscription; 3],
}

// What the panel gets to draw in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Room {
    pub max_height: f32,
    pub beside: Beside,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Beside {
    Page,
    Miniplayer,
    // It fills a panel that has its own frame and close button.
    FullScreen,
}

struct Line {
    video: Rc<VideoCard>,
    // Counted in rows.
    y: Transition,
}

impl EventEmitter<PageEvent> for QueuePanel {}

impl QueuePanel {
    pub fn new(queue: Entity<Queue>, home: FocusHandle, cx: &mut Context<Self>) -> Self {
        let save = cx.new(PlaylistForm::new);
        let subscriptions = [
            cx.observe(&queue, |this, _, cx| this.follow(cx)),
            cx.subscribe(&save, |_, _, event: &PageEvent, cx| cx.emit(event.clone())),
            Extensions::redraw_with_brandings(cx),
        ];
        Self {
            queue,
            save,
            lines: Vec::new(),
            drag: None,
            is_pressed: Rc::default(),
            scroll: ScrollHandle::new(),
            focus: cx.focus_handle(),
            home,
            focused: 0,
            wanted: None,
            current: None,
            room: Room { max_height: 0.0, beside: Beside::Page },
            height: Transition::at(0.0),
            is_open: true,
            is_open_in_mini: false,
            _subscriptions: subscriptions,
        }
    }

    pub fn is_shown(&self) -> bool {
        !self.lines.is_empty()
    }

    // Whether there are rows for the keys to move through.
    pub fn has_rows(&self) -> bool {
        self.is_shown() && self.is_open()
    }

    fn is_open(&self) -> bool {
        match self.room.beside {
            Beside::Page => self.is_open,
            Beside::Miniplayer => self.is_open_in_mini,
            Beside::FullScreen => true,
        }
    }

    pub fn tell(&self, texts: &mut Texts, cx: &App) {
        if self.is_shown() && self.has_rows() {
            let lines = self.lines.iter().enumerate();
            lines.for_each(|(index, line)| tell_video(&line.video, row_spot(index), texts, cx));
        }
    }

    pub fn find_scroller(&self) -> Scroller {
        Scroller::Page(self.scroll.clone())
    }

    pub fn show_row(&mut self, row: usize, cx: &mut Context<Self>) {
        self.wanted = Some(row);
        cx.notify();
    }

    pub fn reveal_current(&mut self, cx: &mut Context<Self>) {
        self.wanted = self.current;
        cx.notify();
    }

    fn follow(&mut self, cx: &mut Context<Self>) {
        let queue = self.queue.read(cx);
        let entries = queue.entries();
        let is_same = entries.len() == self.lines.len()
            && entries.iter().zip(&self.lines).all(|(entry, line)| *entry.id() == line.video.video_id);
        if !is_same {
            self.drag = None;
            self.is_pressed.set(false);
        }
        if self.lines.is_empty() {
            self.height = Transition::at(0.0);
            self.is_open = true;
            self.is_open_in_mini = false;
            self.scroll.set_offset(Point::default());
        }
        let mut places: HashMap<_, _> =
            take(&mut self.lines).into_iter().map(|line| (line.video.video_id.clone(), line.y)).collect();
        let line = |(index, video): (usize, Rc<VideoCard>)| {
            let y = places.remove(&video.video_id).unwrap_or_else(|| Transition::at(index as f32));
            Line { video, y }
        };
        self.lines = entries.iter().map(|entry| entry.video.clone()).enumerate().map(line).collect();
        self.focused = self.focused.min(self.lines.len().saturating_sub(1));
        let current = queue.current();
        if self.current != current {
            self.current = current;
            self.wanted = current.filter(|_| self.drag.is_none());
        }
        self.arrange(cx);
    }

    // Sends every row to its place, with a gap where the dragged one would land.
    fn arrange(&mut self, cx: &mut Context<Self>) {
        let drag = self.drag.as_ref().filter(|drag| drag.has_moved);
        for (index, line) in self.lines.iter_mut().enumerate() {
            if drag.is_some_and(|drag| drag.from == index) {
                continue;
            }
            let place = drag.map_or(index, |drag| drag.place_of(index));
            line.y.go(place as f32, GLIDE_TIME, SLIDE);
            if cx.reduce_motion() {
                line.y = Transition::at(place as f32);
            }
        }
        cx.notify();
    }

    fn header(&self) -> f32 {
        match self.room.beside {
            Beside::Page => HEADER + BORDERS,
            Beside::Miniplayer => BAR + BORDERS,
            Beside::FullScreen => HEADER,
        }
    }

    fn content_height(&self) -> f32 {
        self.lines.len() as f32 * ROW + 2.0 * LIST_PADDING
    }

    fn scrolled(&self) -> f32 {
        -f32::from(self.scroll.offset().y)
    }

    // Goes before every frame with the panel in it. Returns the height it has in this one.
    pub fn fit(&mut self, room: Room, is_out_of_sight: bool, window: &Window, cx: &mut Context<Self>) -> f32 {
        if !self.is_shown() {
            return 0.0;
        }
        let jumps = is_out_of_sight || cx.reduce_motion() || (self.room != room && self.height.value() > 0.0);
        self.room = room;
        let header = self.header();
        let rows = if self.has_rows() { self.content_height().min((room.max_height - header).max(0.0)) } else { 0.0 };
        if jumps {
            self.height = Transition::at(header + rows);
        } else {
            self.height.go(header + rows, GLIDE_TIME, SLIDE);
        }
        if let Some(wanted) = self.wanted.take_if(|_| rows > 0.0) {
            let top = LIST_PADDING + wanted as f32 * ROW;
            let scrolled = self.scrolled();
            let shown = scrolled.min(top - LIST_PADDING).max(top + ROW + LIST_PADDING - rows);
            if shown != scrolled {
                self.scroll.set_offset(point(px(0.0), px(-shown)));
            }
        }
        self.scroll_by_drag(window, cx);
        if !self.focus.is_focused(window) {
            self.focused = self.current.unwrap_or(0);
        }
        if self.height.is_running() || self.lines.iter().any(|line| line.y.is_running()) {
            window.request_animation_frame();
        }
        self.height.value()
    }

    fn toggle(&mut self, cx: &mut Context<Self>) {
        let is_mini = self.room.beside == Beside::Miniplayer;
        let is_open = if is_mini { &mut self.is_open_in_mini } else { &mut self.is_open };
        *is_open = !*is_open;
        self.wanted = self.current;
        cx.notify();
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !cx.global::<Backend>().youtube.account().is_signed_in() {
            cx.emit(PageEvent::Notice(text::queue::SIGN_IN_TO_SAVE.get().into()));
            return;
        }
        let video_ids = self.lines.iter().map(|line| line.video.video_id.to_string()).collect();
        self.save.update(cx, |form, cx| form.create(text::queue::SAVE_TITLE.get(), video_ids, window, cx));
    }

    fn remove(&mut self, video_id: &str, cx: &mut Context<Self>) {
        self.queue.update(cx, |queue, cx| queue.remove(video_id, cx));
    }

    fn start_drag(&mut self, video_id: &str, pointer: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(from) = self.lines.iter().position(|line| line.video.video_id == *video_id) else { return };
        window.focus(&self.focus, cx);
        self.focused = from;
        let top = f32::from(self.scroll.bounds().top()) - self.scrolled() + LIST_PADDING;
        let grip = f32::from(pointer.y) - top - self.lines[from].y.value() * ROW;
        self.drag = Some(RowDrag::new(from, grip, pointer));
        self.is_pressed.set(true);
        cx.notify();
    }

    // Where the dragged row is, counted in rows.
    fn dragged_place(&self, drag: &RowDrag) -> f32 {
        let top = f32::from(self.scroll.bounds().top()) - self.scrolled() + LIST_PADDING;
        let place = (drag.top() - top) / ROW;
        place.clamp(0.0, self.lines.len().saturating_sub(1) as f32)
    }

    fn drag_to(&mut self, pointer: Point<Pixels>, cx: &mut Context<Self>) {
        if self.drag.as_mut().is_some_and(|drag| drag.pull(pointer)) {
            self.aim_drag(cx);
            cx.notify();
        }
    }

    fn aim_drag(&mut self, cx: &mut Context<Self>) {
        let Some(to) = self.drag.as_ref().map(|drag| self.dragged_place(drag).round() as usize) else { return };
        if let Some(drag) = &mut self.drag
            && drag.to != to
        {
            drag.to = to;
            self.arrange(cx);
        }
    }

    fn scroll_by_drag(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(drag) = self.drag.as_mut().filter(|drag| drag.has_moved) else { return };
        let step = drag.scroll_step(self.scroll.bounds());
        let scrolled = self.scrolled();
        let next = (scrolled + step).clamp(0.0, f32::from(self.scroll.max_offset().y).max(0.0));
        let has_room = if step < 0.0 { scrolled > 0.0 } else { self.scroll.max_offset().y > px(scrolled) };
        if step == 0.0 || !has_room {
            return;
        }
        self.scroll.set_offset(point(px(0.0), px(-next)));
        self.aim_drag(cx);
        window.request_animation_frame();
    }

    fn end_drag(&mut self, is_dropped: bool, cx: &mut Context<Self>) {
        self.is_pressed.set(false);
        let Some(place) = self.drag.as_ref().map(|drag| self.dragged_place(drag)) else { return };
        let Some(drag) = self.drag.take().filter(|drag| drag.has_moved) else { return };
        // From where it was let go.
        self.lines[drag.from].y = Transition::at(place);
        if is_dropped && drag.to != drag.from {
            self.focused = drag.to;
            self.queue.update(cx, |queue, cx| queue.move_entry(drag.from, drag.to, cx));
            cx.notify();
        } else {
            self.arrange(cx);
        }
    }

    fn focus_row(&mut self, index: usize, cx: &mut Context<Self>) {
        self.focused = index.min(self.lines.len().saturating_sub(1));
        self.wanted = Some(self.focused);
        cx.notify();
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let modifiers = event.keystroke.modifiers;
        let key = event.keystroke.key.as_str();
        let is_on_row = self.focus.is_focused(window) && self.has_rows();
        if modifiers.control || modifiers.platform || modifiers.shift || !is_on_row {
            return;
        }
        if self.drag.is_some() {
            if key == "escape" {
                self.end_drag(false, cx);
            }
            cx.stop_propagation();
            return;
        }
        let focused = self.focused;
        match key {
            "up" | "down" if modifiers.alt => {
                let to = if key == "up" { focused.saturating_sub(1) } else { focused + 1 };
                if to < self.lines.len() {
                    self.queue.update(cx, |queue, cx| queue.move_entry(focused, to, cx));
                    self.focus_row(to, cx);
                }
            }
            _ if modifiers.alt => return,
            "up" => self.focus_row(focused.saturating_sub(1), cx),
            "down" => self.focus_row(focused + 1, cx),
            // Goes on into what is beside it.
            "tab" if self.room.beside != Beside::Page => {
                window.focus_next(cx);
                if self.focus.is_focused(window) {
                    window.focus(&self.home, cx);
                }
            }
            // Closes the panel around it.
            "escape" if self.room.beside == Beside::FullScreen => return,
            "tab" | "escape" => window.focus(&self.home, cx),
            "home" => self.focus_row(0, cx),
            "end" => self.focus_row(usize::MAX, cx),
            "delete" => {
                let Some(id) = self.lines.get(focused).map(|line| line.video.video_id.clone()) else { return };
                self.remove(&id, cx);
            }
            "enter" => {
                let Some(line) = self.lines.get(focused) else { return };
                cx.emit(PageEvent::Go(line.place()));
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    fn render_row(&self, index: usize, is_dragged: bool, window: &Window, cx: &Context<Self>) -> Option<Div> {
        let theme = cx.global::<Theme>();
        let line = self.lines.get(index)?;
        let place = match &self.drag {
            Some(drag) if is_dragged => self.dragged_place(drag),
            _ => line.y.value(),
        };
        let video = &line.video;
        let id = video.video_id.clone();
        let has_ring = self.focused == index && self.focus.is_focused(window) && window.last_input_was_keyboard();
        let is_current = self.current == Some(index);
        let ring = match (has_ring, is_dragged) {
            (true, _) => theme.text.into(),
            (_, true) => theme.outline.into(),
            _ => transparent_black(),
        };
        let icon = if is_current { Icon::Play } else { Icon::DragHandle };
        let handle = div()
            .id("handle")
            .w(px(24.0))
            .h(px(ROW - 12.0))
            .flex()
            .items_center()
            .justify_center()
            .cursor(CursorStyle::OpenHand)
            .tooltip(tooltip("Drag to reorder"))
            .child(icon.view(if is_current { 14.0 } else { 20.0 }, theme.text_secondary))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener({
                    let id = id.clone();
                    move |this, event: &MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        window.prevent_default();
                        this.start_drag(&id, event.position, window, cx);
                    }
                }),
            )
            .into_any_element();
        let remove = {
            let id = id.clone();
            let hover = theme.chip_hover;
            div()
                .id("remove")
                .size(px(32.0))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .rounded_full()
                .when(!has_ring, |remove| remove.invisible().group_hover(GROUP, |style| style.visible()))
                .hover(move |style| style.bg(hover))
                .tooltip(tooltip(text::queue::REMOVE.get()))
                .child(Icon::Delete.view(20.0, theme.text))
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.remove(&id, cx);
                }))
        };
        let (opened, asked) = (id.clone(), video.clone());
        let hover = theme.chip;
        let frame = div()
            .id(id)
            .text_spot(row_spot(index))
            .group(GROUP)
            .px_2()
            .border_2()
            .border_color(ring)
            .cursor_pointer()
            .map(|row| match (is_dragged, is_current) {
                (true, _) => row.rounded(px(8.0)).bg(theme.menu).shadow_lg(),
                (_, true) => row.bg(theme.chip),
                _ => row.hover(move |style| style.bg(hover)),
            })
            .on_click(cx.listener(move |_, _, _, cx| cx.emit(PageEvent::Go(Place::video(opened.to_string())))))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |_, event: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    let place = Place::video(asked.video_id.to_string());
                    let channel = asked.channel_id.as_deref();
                    let menu = ContextMenu::queued_video(event.position, place, &asked.video_id, channel);
                    cx.emit(PageEvent::Menu(menu));
                }),
            );
        let row = fill_row(frame, handle, video, theme, cx).child(remove);
        Some(div().absolute().left_0().right_0().top(px(LIST_PADDING + place * ROW)).h(px(ROW)).child(row))
    }

    fn render_list(&self, window: &Window, cx: &Context<Self>) -> Stateful<Div> {
        let (scrolled, view) = (self.scrolled(), self.height.value() - self.header());
        let dragged = self.drag.as_ref().filter(|drag| drag.has_moved).map(|drag| drag.from);
        let visible = scrolled / ROW - 1.0 - SPARE..(scrolled + view) / ROW + SPARE;
        let rows = self.lines.iter().enumerate();
        let rows = rows.filter(|(index, line)| Some(*index) != dragged && visible.contains(&line.y.value()));
        let rows = rows.filter_map(|(index, _)| self.render_row(index, false, window, cx));
        let content = div()
            .relative()
            .w_full()
            .h(px(self.content_height()))
            .children(rows)
            .children(dragged.and_then(|index| self.render_row(index, true, window, cx)));
        div()
            .id("queue-rows")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .restrict_scroll_to_axis()
            .track_scroll(&self.scroll)
            .child(content)
    }

    fn render_buttons(&self, theme: &Theme, cx: &Context<Self>) -> [Stateful<Div>; 2] {
        [
            button("save-queue", Icon::Save, text::queue::SAVE.get(), true, theme).on_click(cx.listener(
                |this, _, window, cx| {
                    cx.stop_propagation();
                    this.save(window, cx);
                },
            )),
            button("clear-queue", Icon::Delete, text::queue::CLEAR.get(), true, theme).on_click(cx.listener(
                |this, _, _, cx| {
                    cx.stop_propagation();
                    this.queue.update(cx, |queue, cx| queue.clear(cx));
                },
            )),
        ]
    }

    fn render_header(&self, theme: &Theme, cx: &Context<Self>) -> Div {
        let queue = self.queue.read(cx);
        let next = queue.next().filter(|_| !self.is_open());
        let line = div()
            .flex()
            .min_w_0()
            .gap_1()
            .text_size(px(12.0))
            .line_height(px(18.0))
            .text_color(theme.text_secondary)
            .map(|line| match next {
                Some(next) => line
                    .child(
                        div()
                            .text_color(theme.text)
                            .font_weight(FontWeight::MEDIUM)
                            .child(format!("{}:", word(Word::Next, cx))),
                    )
                    .child(div().truncate().child(next.video.look(cx).0)),
                None => line.child(queue.position().clone()),
            });
        let title =
            div().text_size(px(18.0)).line_height(px(26.0)).headline().truncate().child(text::queue::TITLE.get());
        let (icon, hint) = match self.is_open() {
            true => (Icon::ExpandLess, text::queue::COLLAPSE.get()),
            false => (Icon::ExpandMore, text::queue::EXPAND.get()),
        };
        div()
            .h(px(HEADER))
            .flex_none()
            .flex()
            .pl_4()
            .pr_2()
            .pt_3()
            .when(self.is_open(), |header| header.border_b_1().border_color(theme.outline))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(title)
                    .child(line)
                    .child(div().flex().ml(px(-8.0)).h(px(40.0)).children(self.render_buttons(theme, cx))),
            )
            .child(match self.room.beside {
                Beside::FullScreen => room_for_close(),
                _ => button("fold-queue", icon, hint, true, theme)
                    .on_click(cx.listener(|this, _, _, cx| this.toggle(cx)))
                    .into_any_element(),
            })
    }

    // The one line below the miniplayer.
    fn render_bar(&self, theme: &Theme, cx: &Context<Self>) -> Stateful<Div> {
        let queue = self.queue.read(cx);
        let next = queue.next().map(|next| next.video.look(cx).0);
        let is_open = self.is_open_in_mini;
        let hover = theme.chip;
        let line = div()
            .flex()
            .gap_1()
            .text_size(px(14.0))
            .line_height(px(20.0))
            .child(div().font_weight(FontWeight::MEDIUM).child(text::queue::TITLE.get()))
            .child(div().text_color(theme.text_secondary).child("•"))
            .child(div().text_color(theme.text_secondary).child(queue.position().clone()));
        let next = next.map(|title| {
            div()
                .flex()
                .gap_1()
                .text_size(px(12.0))
                .line_height(px(16.0))
                .text_color(theme.text_secondary)
                .child(format!("{}:", word(Word::Next, cx)))
                .child(div().truncate().child(title))
        });
        div()
            .id("queue-bar")
            .h(px(BAR))
            .flex_none()
            .flex()
            .items_center()
            .pl_4()
            .pr_2()
            .cursor_pointer()
            .hover(move |style| style.bg(hover))
            .when(is_open, |bar| bar.border_b_1().border_color(theme.outline))
            .on_click(cx.listener(|this, _, _, cx| this.toggle(cx)))
            .child(div().flex_1().min_w_0().flex().flex_col().child(line).children(next))
            .when(is_open, |bar| bar.children(self.render_buttons(theme, cx)))
            .child(
                div()
                    .size(px(40.0))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(if is_open { Icon::ExpandMore } else { Icon::ExpandLess }.view(24.0, theme.text)),
            )
    }
}

impl Line {
    fn place(&self) -> Place {
        Place::video(self.video.video_id.to_string())
    }
}

fn row_spot(index: usize) -> TextSpot {
    TextSpot { part: ROWS, row: index as u64 }
}

impl Render for QueuePanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.global::<Theme>();
        if !self.is_shown() {
            return div().child(self.save.clone());
        }
        let height = self.height.value();
        let is_mini = self.room.beside == Beside::Miniplayer;
        let panel = div()
            .relative()
            .flex()
            .flex_col()
            .w_full()
            .h(px(height))
            .when(self.room.beside != Beside::FullScreen, |panel| {
                panel.rounded(px(12.0)).border_1().border_color(theme.outline)
            })
            .when(is_mini, |panel| panel.bg(theme.menu))
            .overflow_hidden()
            .on_scroll({
                let list = self.scroll.clone();
                move |event, window, cx| hold_page(event, -list.offset().y, list.max_offset().y, window, cx)
            })
            .map(|panel| {
                if is_mini {
                    panel.child(self.render_bar(theme, cx))
                } else {
                    panel.child(self.render_header(theme, cx))
                }
            })
            .when(height > self.header() + 1.0, |panel| {
                let bar = scrollbar(&Scroller::Page(self.scroll.clone()));
                let list = div().relative().flex_1().min_h_0().flex().flex_col();
                panel.child(list.child(self.render_list(window, cx)).child(bar))
            });
        div()
            .relative()
            .track_focus(&self.focus)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    window.focus(&this.home, cx);
                    window.prevent_default();
                }),
            )
            .on_key_down(cx.listener(Self::on_key))
            .child(panel)
            .child(
                DragWatch {
                    list: cx.weak_entity(),
                    is_moving: self.drag.as_ref().is_some_and(|drag| drag.has_moved),
                    is_pressed: self.is_pressed.clone(),
                    drag_to: Self::drag_to,
                    drop: |this, cx| this.end_drag(true, cx),
                }
                .view(),
            )
            .child(self.save.clone())
    }
}
