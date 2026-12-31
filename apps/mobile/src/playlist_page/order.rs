use ferristube_phone_sys::{Haptic, haptic};
use ferristube_ui::RowDrag;
use ferristube_ui::theme::Theme;
use gpui::prelude::*;
use gpui::{
    AnyElement, App, Context, DispatchPhase, Div, HitboxBehavior, LongPressEvent, Move, Pixels, Point, TouchPhase,
    Window, canvas, div, moved, point, px,
};

use super::{PlaylistPage, Row};
use crate::motion::{SHEET, Spring};
use crate::small_row::{small_row, small_row_height};
use crate::tabs::bar_height;

// Rows that go to another place: by a finger that rests on one and then moves it, or because one came or left.
impl PlaylistPage {
    pub(super) fn can_reorder(&self) -> bool {
        // The places among some of the videos aren't those in the playlist.
        let is_whole = self.who.is_some() && !self.is_filtered() && !self.is_leaving();
        is_whole && self.header.as_ref().is_some_and(|header| header.rights.can_reorder)
    }

    // Where the first video is in the window, even if it's scrolled away.
    #[expect(clippy::cast_precision_loss, reason = "no playlist is that long")]
    fn first_top(&self) -> Option<f32> {
        let index = self.list.logical_scroll_top().item_ix.max(1);
        let bounds = self.list.bounds_for_item(index)?;
        Some(f32::from(bounds.top()) - (index - 1) as f32 * small_row_height())
    }

    // Returns whether there is a row to move.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss,
        reason = "it's a place on the screen, and not above the first row"
    )]
    fn lift(&mut self, finger: Point<Pixels>, cx: &mut Context<Self>) -> bool {
        let Some(top) = self.first_top().filter(|_| self.can_reorder()) else { return false };
        let at = (f32::from(finger.y) - top) / small_row_height();
        let row = (at >= 0.0)
            .then_some(at as usize)
            .filter(|index| self.rows.get(*index).is_some_and(|row| row.edits.set_id.is_some()));
        let Some(index) = row else { return false };
        haptic(Haptic::LongPress);
        self.drag = Some(RowDrag::new(index, f32::from(finger.y) - top - index as f32 * small_row_height(), finger));
        cx.notify();
        true
    }

    fn drag_to(&mut self, finger: Point<Pixels>, cx: &mut Context<Self>) {
        if let Some(drag) = &mut self.drag {
            drag.pull(finger);
            self.aim(cx);
        }
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss,
        reason = "it's kept among the rows"
    )]
    fn aim(&mut self, cx: &mut Context<Self>) {
        let last = self.rows.len().saturating_sub(1);
        let (Some(first), Some(drag)) = (self.first_top(), &mut self.drag) else { return };
        let to = ((drag.top() - first) / small_row_height()).round().clamp(0.0, last as f32) as usize;
        if drag.to != to {
            drag.to = to;
            haptic(Haptic::Tick);
            self.make_room(cx);
        }
    }

    // Leaves a gap where the row would land.
    #[expect(clippy::cast_precision_loss, reason = "no playlist is that long")]
    fn make_room(&mut self, cx: &mut Context<Self>) {
        let Some(drag) = &self.drag else { return };
        for (index, row) in self.rows.iter_mut().enumerate().filter(|(index, _)| *index != drag.from) {
            let shift = (drag.place_of(index) as f32 - index as f32) * small_row_height();
            if (row.shift.target() - shift).abs() > 0.5 {
                row.shift.go(shift, SHEET, cx);
            }
        }
    }

    // Near an edge, the list goes on by itself.
    pub(super) fn scroll_by_drag(&mut self, window: &Window, cx: &mut Context<Self>) {
        let mut bounds = self.list.viewport_bounds();
        // The list goes on behind the bar with the tabs, where no finger gets to.
        bounds.size.height -= bar_height(window);
        let Some(step) = self.drag.as_mut().filter(|drag| drag.has_moved).map(|drag| drag.scroll_step(bounds)) else {
            return;
        };
        if step != 0.0 {
            self.list.scroll_by(px(step));
            self.aim(cx);
            window.request_motion_frame();
        }
    }

    #[expect(clippy::cast_precision_loss, reason = "no playlist is that long")]
    fn drop_row(&mut self, cx: &mut Context<Self>) {
        let first = self.first_top();
        let Some(drag) = self.drag.take() else { return };
        let (from, to) = (drag.from, drag.to);
        // It glides on from where the finger left it.
        if let (Some(first), Some(row)) = (first, self.rows.get_mut(from)) {
            row.shift = Spring::at(drag.top() - first - from as f32 * small_row_height());
        }
        self.settle(cx);
        if from != to {
            self.move_to(from, to, cx);
        }
        cx.notify();
    }

    pub(super) fn cancel_drag(&mut self, cx: &mut Context<Self>) {
        if self.drag.take().is_some() {
            self.settle(cx);
            cx.notify();
        }
    }

    fn settle(&mut self, cx: &mut Context<Self>) {
        for row in &mut self.rows {
            if row.shift.value() != 0.0 {
                row.shift.go(0.0, SHEET, cx);
            }
        }
    }

    #[expect(clippy::cast_precision_loss, reason = "no playlist is that long")]
    pub(super) fn move_row(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        let row = self.rows.remove(from);
        self.rows.insert(to, row);
        let old = |index: usize| match index {
            index if index == to => from,
            index if from < to => index + 1,
            index => index - 1,
        };
        let (first, last) = (from.min(to), from.max(to));
        for (index, row) in self.rows.iter_mut().enumerate().take(last + 1).skip(first) {
            row.shift = Spring::at((old(index) as f32 - index as f32) * small_row_height() + row.shift.value());
            row.shift.go(0.0, SHEET, cx);
        }
        cx.notify();
    }

    pub(super) fn take_row(&mut self, at: usize, cx: &mut Context<Self>) -> Row {
        let row = self.rows.remove(at);
        self.list.splice(at + 1..at + 2, 0);
        self.removed += 1;
        self.slide_from(at, small_row_height(), cx);
        row
    }

    pub(super) fn put_row(&mut self, at: usize, row: Row, cx: &mut Context<Self>) {
        self.rows.insert(at, Row { shift: Spring::at(0.0), ..row });
        self.list.splice(at + 1..at + 1, 1);
        self.removed = self.removed.saturating_sub(1);
        self.slide_from(at + 1, -small_row_height(), cx);
    }

    fn slide_from(&mut self, first: usize, shift: f32, cx: &mut Context<Self>) {
        for row in self.rows.iter_mut().skip(first) {
            row.shift = Spring::at(shift + row.shift.value());
            row.shift.go(0.0, SHEET, cx);
        }
        self.count_again();
        cx.notify();
    }

    pub(super) fn render_row(&self, index: usize, window: &Window, cx: &Context<Self>) -> AnyElement {
        let Some(row) = self.rows.get(index) else { return div().into_any_element() };
        let shift = point(px(0.0), px(row.shift.follow(window)));
        // The finger has it.
        if self.drag.as_ref().is_some_and(|drag| drag.from == index) {
            return div().w_full().h(px(small_row_height())).into_any_element();
        }
        moved(self.render_video(index, row, cx), Move { shift, ..Move::default() }).into_any_element()
    }

    fn render_video(&self, index: usize, row: &Row, cx: &Context<Self>) -> impl IntoElement + use<> {
        let (opener, asker) = (cx.weak_entity(), cx.weak_entity());
        small_row(
            index,
            &row.video,
            cx.global::<Theme>(),
            move |video, _, cx| {
                let _ = opener.update(cx, |this, cx| this.play(video, cx));
            },
            Some(move |_: &_, _: &mut Window, cx: &mut App| {
                let _ = asker.update(cx, |this, cx| this.offer_row(index, cx));
            }),
            cx,
        )
    }

    // The row that the finger holds, above all others.
    pub(super) fn render_dragged(&self, cx: &Context<Self>) -> Option<Div> {
        let drag = self.drag.as_ref()?;
        let row = self.render_video(drag.from, self.rows.get(drag.from)?, cx);
        let top = px(drag.top()) - self.list.viewport_bounds().top();
        let lifted = div().w_full().bg(cx.global::<Theme>().menu).shadow_lg().child(row);
        let still = Move { takes_touches: false, ..Move::default() };
        Some(div().absolute().left_0().w_full().top(top).child(moved(lifted, still)))
    }

    // Above the list, so that it hears of a finger that rests before the rows do.
    pub(super) fn drag_area(&self, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        if !self.can_reorder() {
            return None;
        }
        let this = cx.weak_entity();
        let area = canvas(
            |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |_, hitbox, window, _| {
                window.on_mouse_event(move |event: &LongPressEvent, phase, window, cx| match event.phase {
                    TouchPhase::Started if phase == DispatchPhase::Bubble && hitbox.is_hovered(window) => {
                        if this.update(cx, |this, cx| this.lift(event.start_position, cx)).unwrap_or(false) {
                            window.prevent_default();
                            cx.stop_propagation();
                        }
                    }
                    TouchPhase::Moved if phase == DispatchPhase::Capture => {
                        let _ = this.update(cx, |this, cx| {
                            if this.drag.is_some() {
                                this.drag_to(event.position, cx);
                                window.redraw_view(cx.entity_id());
                            }
                        });
                    }
                    TouchPhase::Ended if phase == DispatchPhase::Capture => {
                        let _ = this.update(cx, Self::drop_row);
                    }
                    TouchPhase::Cancelled if phase == DispatchPhase::Capture => {
                        let _ = this.update(cx, Self::cancel_drag);
                    }
                    _ => {}
                });
            },
        );
        Some(area.absolute().inset_0())
    }
}
