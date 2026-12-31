use std::time::{Duration, Instant};

use ferristube_link::Command;
use ferristube_phone_sys::{Haptic, haptic};
use ferristube_ui::RowDrag;
use ferristube_ui::theme::Theme;
use gpui::prelude::*;
use gpui::{
    AnyElement, Context, DispatchPhase, Div, HitboxBehavior, LongPressEvent, Move, Pixels, Point, SharedString,
    TouchPhase, Window, canvas, div, moved, point, px,
};

use super::{QueueView, Row, row_height, shared};
use crate::computers::Target;
use crate::motion::{SHEET, Spring};

// So long a row stays where it was put, while the computer's answer is on its way.
const ANSWER_TIME: Duration = Duration::from_millis(1500);

// Rows that were put somewhere else in a computer's queue.
pub(super) struct Put {
    // From where to where, one after the other.
    steps: Vec<(usize, usize)>,
    at: Instant,
    // The order that they were moved in.
    before: Vec<SharedString>,
}

fn order_of(rows: &[Row]) -> Vec<SharedString> {
    rows.iter().map(|row| row.video.id.clone()).collect()
}

impl Put {
    fn waits(&self, known: &[SharedString]) -> bool {
        self.at.elapsed() < ANSWER_TIME && known == self.before
    }

    pub(super) fn arrange(&self, rows: &mut Vec<Row>) {
        if self.waits(&order_of(rows)) {
            for &(from, to) in &self.steps {
                let row = rows.remove(from);
                rows.insert(to, row);
            }
        }
    }
}

// Rows that go to another place, by a finger that rests on one and then moves it.
impl QueueView {
    // Where the first row is in the window, even if it's scrolled away.
    fn first_top(&self) -> f32 {
        f32::from(self.scroll.bounds().top() + self.scroll.offset().y)
    }

    // Where the row that the finger holds is drawn. It stays in sight, also if the finger leaves the list.
    fn held_top(&self, drag: &RowDrag) -> f32 {
        let bounds = self.scroll.bounds();
        let (first, last) = (f32::from(bounds.top()), f32::from(bounds.bottom()) - row_height());
        drag.top().clamp(first, last.max(first))
    }

    // Returns whether there is a row to move.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss,
        reason = "it's a place on the screen, and not above the first row"
    )]
    fn lift(&mut self, finger: Point<Pixels>, cx: &mut Context<Self>) -> bool {
        let count = self.shifts.len();
        let way = f32::from(finger.y) - self.first_top();
        let index = (way / row_height()) as usize;
        // TVs keep their order.
        let is_fixed = matches!(self.of, Some(Target::Tv(_)));
        if is_fixed || count < 2 || way < 0.0 || index >= count {
            return false;
        }
        haptic(Haptic::LongPress);
        self.drag = Some(RowDrag::new(index, way - index as f32 * row_height(), finger));
        cx.notify();
        true
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss,
        reason = "it's kept among the rows"
    )]
    fn aim(&mut self, cx: &mut Context<Self>) {
        let last = self.shifts.len().saturating_sub(1);
        let first = self.first_top();
        let Some(drag) = &mut self.drag else { return };
        let to = ((drag.top() - first) / row_height()).round().clamp(0.0, last as f32) as usize;
        if drag.to == to {
            return;
        }
        drag.to = to;
        haptic(Haptic::Tick);
        // Leaves a gap where the row would land.
        for (index, shift) in self.shifts.iter_mut().enumerate().filter(|(index, _)| *index != drag.from) {
            let way = (drag.place_of(index) as f32 - index as f32) * row_height();
            if (shift.target() - way).abs() > 0.5 {
                shift.go(way, SHEET, cx);
            }
        }
    }

    // Near an edge, the list goes on by itself.
    pub(super) fn scroll_by_drag(&mut self, window: &Window, cx: &mut Context<Self>) {
        let mut bounds = self.scroll.bounds();
        // No finger gets to where the system has its own gestures.
        bounds.size.height -= window.insets().safe_area.bottom;
        let Some(step) = self.drag.as_mut().filter(|drag| drag.has_moved).map(|drag| drag.scroll_step(bounds)) else {
            return;
        };
        if step != 0.0 {
            let lowest = -self.scroll.max_offset().y.abs();
            let offset = (self.scroll.offset().y - px(step)).clamp(lowest, px(0.0));
            self.scroll.set_offset(point(px(0.0), offset));
            self.aim(cx);
            window.request_motion_frame();
        }
    }

    #[expect(clippy::cast_precision_loss, reason = "no queue is that long")]
    fn drop_row(&mut self, cx: &mut Context<Self>) {
        let first = self.first_top();
        let Some(drag) = self.drag.take() else { return };
        let (from, to, held) = (drag.from, drag.to, self.held_top(&drag));
        if from >= self.shifts.len() || to >= self.shifts.len() {
            return cx.notify();
        }
        self.shifts.remove(from);
        // It glides on from where the finger left it, and the others are where they made room.
        self.shifts.insert(to, Spring::at(held - first - to as f32 * row_height()));
        let old = |index: usize| match index {
            index if index < from.min(to) || index > from.max(to) => index,
            index if from < to => index + 1,
            index => index - 1,
        };
        for (index, shift) in self.shifts.iter_mut().enumerate() {
            if index != to {
                *shift = Spring::at((old(index) as f32 - index as f32) * row_height() + shift.value());
            }
            shift.go(0.0, SHEET, cx);
        }
        if from != to {
            self.put(from, to, cx);
        }
        cx.notify();
    }

    fn put(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        let rows = self.rows(cx);
        let Some(computer) = self.of else {
            return self.queue(cx).update(cx, |queue, cx| queue.move_entry(from, to, cx));
        };
        let Some(video) = rows.get(from).and_then(|row| shared(&row.video)) else { return };
        // An earlier one may still be waiting for its answer, which comes in the same order.
        let before = order_of(&self.known_rows(cx));
        let is_first = self.put.as_ref().is_none_or(|put| !put.waits(&before));
        let puts = if is_first { Vec::new() } else { self.put.take().map(|put| put.steps).unwrap_or_default() };
        let steps = puts.into_iter().chain([(from, to)]).collect();
        self.put = Some(Put { steps, at: Instant::now(), before });
        self.tell(computer, Command::MoveInQueue { video: video.id, to }, cx);
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(ANSWER_TIME).await;
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
    }

    pub(super) fn cancel_drag(&mut self, cx: &mut Context<Self>) {
        if self.drag.take().is_some() {
            self.shifts.iter_mut().for_each(|shift| shift.go(0.0, SHEET, cx));
            cx.notify();
        }
    }

    // A finger that holds one can't know where it belongs once there are others.
    pub(super) fn follow_count(&mut self, count: usize, cx: &mut Context<Self>) {
        if self.shifts.len() != count {
            self.cancel_drag(cx);
            self.shifts.clear();
            self.shifts.resize(count, Spring::at(0.0));
        }
    }

    pub(super) fn render_place(&self, index: usize, row: &Row, window: &Window, cx: &Context<Self>) -> AnyElement {
        // The finger has it.
        if self.drag.as_ref().is_some_and(|drag| drag.from == index) {
            return div().flex_none().w_full().h(px(row_height())).into_any_element();
        }
        let shift = self.shifts.get(index).map_or(0.0, |shift| shift.follow(window));
        let shift = point(px(0.0), px(shift));
        div()
            .flex_none()
            .w_full()
            .child(moved(Self::render_row(index, row, cx), Move { shift, ..Move::default() }))
            .into_any_element()
    }

    // The row that the finger holds, above all others.
    pub(super) fn render_dragged(&self, rows: &[Row], cx: &Context<Self>) -> Option<Div> {
        let drag = self.drag.as_ref()?;
        let row = Self::render_row(drag.from, rows.get(drag.from)?, cx);
        let top = px(self.held_top(drag)) - self.scroll.bounds().top();
        let lifted = div().w_full().bg(cx.global::<Theme>().menu).shadow_lg().child(row);
        let still = Move { takes_touches: false, ..Move::default() };
        Some(div().absolute().left_0().w_full().top(top).child(moved(lifted, still)))
    }

    // Above the list, so that it hears of a finger that rests before the rows do.
    pub(super) fn drag_area(cx: &Context<Self>) -> impl IntoElement + use<> {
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
                            if let Some(drag) = &mut this.drag {
                                drag.pull(event.position);
                                this.aim(cx);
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
        area.absolute().inset_0()
    }
}
