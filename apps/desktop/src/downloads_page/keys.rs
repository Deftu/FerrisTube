use ferristube_downloads::State;
use gpui::{App, Context, KeyDownEvent, Pixels, Point, Window, point, px};

use super::line::{Entry, ROW};
use super::{DownloadsPage, ask_to_remove};
use crate::page_direction::before_end;

impl DownloadsPage {
    fn focus_line(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(line) = self.lines.get(index) else { return };
        self.focused = Some(line.entry.key());
        let top: f32 = self.lines[..index].iter().map(|line| line.entry.height()).sum();
        // With the heading above it.
        let above = if index == 1 { 0.0 } else { top };
        let view = f32::from(self.scroll.bounds().size.height);
        let scrolled = -f32::from(self.scroll.offset().y);
        let shown = scrolled.min(above).max(top + ROW - view);
        if shown != scrolled {
            self.scroll.set_offset(point(px(0.0), px(-shown)));
        }
        cx.notify();
    }

    fn step(&self, from: usize, is_down: bool) -> Option<usize> {
        let is_row = |index: &usize| !matches!(self.lines[*index].entry, Entry::Heading(_));
        if is_down { (from + 1..self.lines.len()).find(is_row) } else { (0..from).rev().find(is_row) }
    }

    // Below the row's own button.
    fn menu_position(&self, index: usize, cx: &App) -> Point<Pixels> {
        let bounds = self.scroll.bounds();
        let top = bounds.top() + self.scroll.offset().y + px(self.lines[index].top.value() + ROW / 2.0);
        point(before_end(bounds, px(80.0), cx), top)
    }

    pub(super) fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let modifiers = event.keystroke.modifiers;
        let key = event.keystroke.key.as_str();
        if modifiers.control || modifiers.platform || !self.focus.is_focused(window) {
            return;
        }
        if self.drag.is_some() {
            if key == "escape" {
                self.cancel_drag();
                cx.notify();
            }
            return cx.stop_propagation();
        }
        let Some(focused) = self.focused.and_then(|focused| self.line_of(focused)) else { return };
        let page = (f32::from(self.scroll.bounds().size.height) / ROW).max(1.0) as usize;
        match key {
            "up" | "down" if modifiers.alt => {
                let from = focused - 1;
                let to = if key == "up" { from.checked_sub(1) } else { Some(from + 1) };
                let Some(to) = to.filter(|to| *to < self.active && from < self.active) else {
                    return cx.stop_propagation();
                };
                if self.can_move(focused, cx) {
                    self.move_active(from, to, cx);
                    self.focus_line(to + 1, cx);
                    self.focused = Some(self.lines[focused].entry.key());
                }
            }
            _ if modifiers.alt => return,
            "menu" | "f10" if key == "menu" || modifiers.shift => {
                let position = self.menu_position(focused, cx);
                self.open_line_menu(focused, position, window, cx);
            }
            _ if modifiers.shift => return,
            "up" | "down" => {
                if let Some(next) = self.step(focused, key == "down") {
                    self.focus_line(next, cx);
                }
            }
            "pageup" => self.focus_line(self.step(focused.saturating_sub(page) + 1, false).unwrap_or(1), cx),
            "pagedown" => {
                let last = self.lines.len() - 1;
                self.focus_line(self.step((focused + page - 1).min(last - 1), true).unwrap_or(last), cx);
            }
            "home" => self.focus_line(1, cx),
            "end" => self.focus_line(self.lines.len() - 1, cx),
            "enter" => self.act_on(focused, cx),
            "delete" => self.delete(focused, window, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    // What the row's main button does.
    fn act_on(&mut self, index: usize, cx: &mut Context<Self>) {
        match self.lines[index].entry.clone() {
            Entry::Heading(_) => {}
            Entry::Damaged(text) => self.download_again(&text, cx),
            Entry::Item(text) => match &text.item.state {
                State::Finished(_) => self.play(text.item.id, cx),
                State::Waiting | State::Downloading { .. } => self.pause(text.item.id, cx),
                State::Paused(_) | State::Failed(_) => self.resume(text.item.id, cx),
            },
        }
    }

    fn delete(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Entry::Item(text) = self.lines[index].entry.clone() else { return };
        if text.is_finished() {
            ask_to_remove(&text.item, &self.confirm, window, cx);
        } else {
            self.cancel(text.item.id, cx);
        }
    }
}
