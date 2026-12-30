use gpui::{Context, Pixels, Point, Window, point, px};

use super::DownloadsPage;
use super::line::{Entry, HEADING, ROW};
use crate::motion::Transition;
use crate::row_drag::RowDrag;

// `RowDrag` counts the unfinished downloads only.
impl DownloadsPage {
    // Where the first unfinished one is in the window.
    fn first_top(&self) -> f32 {
        f32::from(self.scroll.bounds().top() + self.scroll.offset().y) + HEADING
    }

    pub(super) fn start_drag(
        &mut self,
        line: usize,
        pointer: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(from) = line.checked_sub(1).filter(|from| *from < self.active) else { return };
        window.focus(&self.focus, cx);
        self.focused = Some(self.lines[line].entry.key());
        let grip = f32::from(pointer.y) - self.first_top() - from as f32 * ROW;
        self.drag = Some(RowDrag::new(from, grip, pointer));
        self.is_pressed.set(true);
        cx.notify();
    }

    // Where the dragged one is, from the top of the list.
    pub(super) fn dragged_top(&self) -> Option<f32> {
        let last = self.active.saturating_sub(1) as f32 * ROW;
        Some((self.drag.as_ref()?.top() - self.first_top()).clamp(0.0, last) + HEADING)
    }

    pub(super) fn drag_to(&mut self, pointer: Point<Pixels>, cx: &mut Context<Self>) {
        if self.drag.as_mut().is_some_and(|drag| drag.pull(pointer)) {
            self.aim_drag(cx.reduce_motion());
            cx.notify();
        }
    }

    fn aim_drag(&mut self, is_still: bool) {
        let Some(top) = self.dragged_top() else { return };
        let to = ((top - HEADING) / ROW).round() as usize;
        if let Some(drag) = &mut self.drag
            && drag.to != to
        {
            drag.to = to;
            self.arrange(is_still);
        }
    }

    pub(super) fn scroll_by_drag(&mut self, window: &Window) {
        let Some(drag) = self.drag.as_mut().filter(|drag| drag.has_moved) else { return };
        let step = drag.scroll_step(self.scroll.bounds());
        let before = self.scroll.offset().y;
        let after = (before - px(step)).clamp(-self.scroll.max_offset().y, px(0.0));
        if before != after {
            self.scroll.set_offset(point(px(0.0), after));
            self.aim_drag(false);
            window.request_animation_frame();
        }
    }

    pub(super) fn end_drag(&mut self, cx: &mut Context<Self>) {
        self.is_pressed.set(false);
        let top = self.dragged_top();
        let Some((drag, top)) = self.drag.take().filter(|drag| drag.has_moved).zip(top) else { return };
        // From where it was let go.
        self.lines[drag.from + 1].top = Transition::at(top);
        if drag.from == drag.to {
            self.arrange(cx.reduce_motion());
        } else {
            self.move_active(drag.from, drag.to, cx);
        }
        cx.notify();
    }

    pub(super) fn cancel_drag(&mut self) {
        self.is_pressed.set(false);
        if self.drag.take().is_some_and(|drag| drag.has_moved) {
            self.arrange(false);
        }
    }

    pub(super) fn move_active(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        let id = |row: usize| match self.lines.get(row + 1).map(|line| &line.entry) {
            Some(Entry::Item(text)) if row < self.active => Some(text.item.id),
            _ => None,
        };
        let Some(moved) = id(from) else { return };
        let before = id(if to > from { to + 1 } else { to });
        self.list.update(cx, |list, cx| list.move_before(moved, before, cx));
    }
}
