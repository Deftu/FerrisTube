use ferristube_innertube::{PlaylistVideo, RowEdits};
use gpui::prelude::*;
use gpui::{
    ClickEvent, Context, CursorStyle, Div, FontWeight, Hsla, MouseButton, MouseDownEvent, SharedString, Stateful,
    Window, div, px,
};

use super::PlaylistPage;
use super::changes::Undo;
use super::find::row_spot;
use crate::card_details::CardDetails;
use crate::card_margin::HOVER_MARGIN;
use crate::cards::{SMALL_RADIUS, Subject, VIDEO_ASPECT, VideoCard, channel_name, hides_counts};
use crate::icons::Icon;
use crate::motion::{GLIDE_TIME, SLIDE, Transition};
use crate::navigation::PageEvent;
use crate::placeholder::{bar, block};
use crate::theme::Theme;
use crate::tooltip::tooltip;

const THUMBNAIL: f32 = 200.0;
const GAP: f32 = 16.0;
// Every video's, so that a place in the list is easy to tell from a place on the screen.
pub const ROW: f32 = THUMBNAIL / VIDEO_ASPECT + GAP;
const HANDLE: f32 = 28.0;
const TEXT_GAP: f32 = 12.0;
const MORE: f32 = 40.0;
// The button is taller than the title that it belongs to.
const MORE_RISE: f32 = 6.0;
// Farther than a window is tall, a glide would only be a flicker.
const FAR: f32 = 1200.0;
const GROUP: &str = "playlist-video";

pub struct Row {
    pub video: VideoCard,
    pub subject: Subject,
    details: CardDetails,
    pub edits: RowEdits,
    // How far it's from its place, in pixels, while it goes there.
    shift: Transition,
}

impl Row {
    pub fn new(video: PlaylistVideo, playlist: SharedString) -> Self {
        let found = &video.video;
        let details = found.details.as_deref().unwrap_or_default();
        let details = CardDetails::new(details, found.views_length, found.has_bare_views);
        let card = VideoCard::from(video.video).on_page();
        let subject = card.subject(Some(playlist));
        Self { video: card, subject, details, edits: video.edits, shift: Transition::at(0.0) }
    }

    fn glide(&mut self, from: f32, to: f32, is_still: bool) {
        self.shift = Transition::at(if is_still || from.abs() > FAR { to } else { from });
        self.shift.go(to, GLIDE_TIME, SLIDE);
    }
}

// The same rows without anything on them.
pub(super) fn placeholder(height: f32, theme: &Theme) -> Div {
    let picture = THUMBNAIL / VIDEO_ASPECT;
    let rows = (0..).map(|row| row as f32 * ROW).take_while(|top| *top < height).map(|_| {
        div().flex_none().h(px(ROW)).flex().child(block(THUMBNAIL, picture, SMALL_RADIUS, theme)).child(
            div()
                .flex_1()
                .min_w_0()
                .pl(px(TEXT_GAP))
                .child(bar(0.7, 14.0, 20.0, theme))
                .child(bar(0.3, 12.0, 20.0, theme))
                .child(bar(0.2, 12.0, 20.0, theme)),
        )
    });
    div().flex().flex_col().children(rows)
}

impl PlaylistPage {
    pub(super) fn move_row(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        let mut row = self.rows.remove(from);
        let old = |index: usize| match index {
            index if index == to => from,
            index if index > to => index - 1,
            index => index + 1,
        };
        row.shift = Transition::at(self.carried.take().unwrap_or_else(|| row.shift.value()));
        self.rows.insert(to, row);
        if self.focused == from {
            self.focused = to;
        }
        let is_still = cx.reduce_motion();
        let (first, last) = (from.min(to), from.max(to));
        for (index, row) in self.rows.iter_mut().enumerate().take(last + 1).skip(first) {
            let shift = (old(index) as f32 - index as f32) * ROW + row.shift.value();
            row.glide(shift, 0.0, is_still);
        }
        self.keep_moving();
        cx.notify();
    }

    pub(super) fn take_row(&mut self, at: usize, is_removal: bool, cx: &mut Context<Self>) -> Undo {
        let row = Box::new(self.rows.remove(at));
        self.list.splice(at + 1..at + 2, 0);
        self.removed += usize::from(is_removal);
        self.focused = self.focused.min(self.rows.len().saturating_sub(1));
        self.slide_from(at, ROW, cx);
        Undo::Insert { at, row, was_removed: is_removal }
    }

    pub(super) fn put_row(&mut self, at: usize, mut row: Row, was_removed: bool, cx: &mut Context<Self>) {
        row.shift = Transition::at(0.0);
        self.rows.insert(at, row);
        self.list.splice(at + 1..at + 1, 1);
        self.removed -= usize::from(was_removed);
        self.slide_from(at + 1, -ROW, cx);
    }

    fn slide_from(&mut self, first: usize, shift: f32, cx: &mut Context<Self>) {
        let is_still = cx.reduce_motion();
        for row in self.rows.iter_mut().skip(first) {
            let shift = shift + row.shift.value();
            row.glide(shift, 0.0, is_still);
        }
        self.count_again();
        self.keep_moving();
        cx.notify();
    }

    // Leaves a gap where the dragged row would land.
    pub(super) fn make_room(&mut self, cx: &mut Context<Self>) {
        let is_still = cx.reduce_motion();
        let drag = self.drag.as_ref().filter(|drag| drag.has_moved);
        for (index, row) in self.rows.iter_mut().enumerate() {
            let place = drag.filter(|drag| drag.from != index).map_or(index, |drag| drag.place_of(index));
            let shift = (place as f32 - index as f32) * ROW;
            if is_still {
                row.shift = Transition::at(shift);
            } else {
                row.shift.go(shift, GLIDE_TIME, SLIDE);
            }
        }
        self.keep_moving();
        cx.notify();
    }

    pub(super) fn close_gap(&mut self) {
        self.rows.iter_mut().for_each(|row| row.shift.go(0.0, GLIDE_TIME, SLIDE));
        self.keep_moving();
    }

    pub(super) fn render_video(&self, index: usize, is_dragged: bool, window: &Window, cx: &Context<Self>) -> Div {
        let Some(row) = self.rows.get(index) else { return div() };
        let theme = cx.global::<Theme>();
        let has_ring = self.focused == index && self.focus.is_focused(window) && window.last_input_was_keyboard();
        let is_gone = !is_dragged && self.drag.as_ref().is_some_and(|drag| drag.has_moved && drag.from == index);
        let video = &row.video;
        let channel = video
            .channel
            .as_ref()
            .map(|name| channel_name(name, video.channel_id.as_ref(), video.is_verified, theme, cx));
        let (title, image) = video.look(cx);
        let frame = self
            .render_frame(index, row, has_ring, is_dragged, theme, cx)
            .flex()
            .when(self.has_handles(), |frame| frame.child(self.render_handle(index, row, theme, cx)))
            .child(video.thumbnail.view_of(image, THUMBNAIL, THUMBNAIL / VIDEO_ASPECT, theme))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .pl(px(TEXT_GAP))
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .text_size(px(12.0))
                    .line_height(px(18.0))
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
                    .children(channel)
                    .children(row.details.view(hides_counts(cx), theme)),
            )
            .child(render_more(index, theme, cx));
        let shift = if is_dragged { 0.0 } else { row.shift.value() };
        div().h(px(ROW)).when(is_gone, |row| row.invisible()).child(div().relative().top(px(shift)).child(frame))
    }

    fn render_frame(
        &self,
        index: usize,
        row: &Row,
        has_ring: bool,
        is_dragged: bool,
        theme: &Theme,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let opened = row.subject.clone();
        let back = div()
            .absolute()
            .inset(px(-HOVER_MARGIN))
            .rounded(px(12.0 + HOVER_MARGIN))
            .bg(Hsla::from(theme.chip).opacity(0.5));
        let back = if is_dragged {
            back.bg(theme.menu).shadow_lg()
        } else if has_ring {
            back.border_2().border_color(theme.text)
        } else {
            back.invisible().group_hover(GROUP, |style| style.visible())
        };
        div()
            .id(("playlist-row", index))
            .text_spot(row_spot(index))
            .group(GROUP)
            .relative()
            .h(px(ROW - GAP))
            .cursor_pointer()
            .on_click(cx.listener(move |_, _, _, cx| cx.emit(PageEvent::Go(opened.place()))))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    this.open_row_menu(index, event.position, window, cx);
                }),
            )
            .child(back)
    }

    fn render_handle(&self, index: usize, row: &Row, theme: &Theme, cx: &Context<Self>) -> Stateful<Div> {
        let handle = div().id("handle").relative().w(px(HANDLE)).h_full().flex_none().flex().items_center();
        if !self.can_reorder(row) {
            return handle;
        }
        handle
            .cursor(CursorStyle::OpenHand)
            .tooltip(tooltip("Drag to reorder"))
            .child(Icon::DragHandle.view(24.0, theme.text_secondary))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    window.prevent_default();
                    this.start_drag(index, event.position, window, cx);
                }),
            )
            // Or it would open the video.
            .on_click(|_, _, cx| cx.stop_propagation())
    }

    pub(super) fn can_reorder(&self, row: &Row) -> bool {
        row.edits.set_id.is_some() && self.has_handles()
    }

    pub(super) fn has_handles(&self) -> bool {
        // The places among some of the videos aren't those in the playlist.
        self.filter.is_none() && self.header.as_ref().is_some_and(|header| header.rights.can_reorder)
    }
}

fn render_more(index: usize, theme: &Theme, cx: &Context<PlaylistPage>) -> Stateful<Div> {
    let hover = theme.chip_hover;
    div()
        .id("more")
        .relative()
        .size(px(MORE))
        .mt(px(-MORE_RISE))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .cursor_pointer()
        .hover(move |style| style.bg(hover))
        .child(Icon::More.view(24.0, theme.text))
        .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
            cx.stop_propagation();
            this.open_row_menu(index, event.position(), window, cx);
        }))
}
