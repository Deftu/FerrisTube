use ferristube_ui::downloads::Kind;
use gpui::{App, Context, KeyDownEvent, Pixels, Point, Window, point, px};

use super::deed::{Deed, Stop};
use super::{DownloadsPanel, ROW};
use crate::downloads_page::ask_to_remove;
use crate::page_direction::{arrow_key, before_end};

impl DownloadsPanel {
    pub(super) fn is_at(&self, stop: Stop, window: &Window) -> bool {
        self.cursor == Some(stop) && window.last_input_was_keyboard()
    }

    // Everything the keys can reach, from the top.
    pub(super) fn stops(&self, cx: &Context<Self>) -> Vec<Stop> {
        let list = self.list.read(cx);
        let rows = self.rows.iter().flat_map(|row| {
            let id = row.text.item.id;
            let deeds = Deed::of(row.text.kind, list.export_of(id).is_some());
            deeds.iter().map(move |deed| Stop::Row(id, *deed))
        });
        self.all.map(|_| Stop::All).into_iter().chain(rows).chain([Stop::ShowAll]).collect()
    }

    pub(super) fn cursor_row(&self) -> Option<usize> {
        if let Some(Stop::Row(id, _)) = self.cursor { self.row_of(id) } else { None }
    }

    // `row` is where the cursor was before the rows changed.
    pub(super) fn mend_cursor(&mut self, row: Option<usize>, cx: &Context<Self>) {
        let Some(cursor) = self.cursor else { return };
        let stops = self.stops(cx);
        if stops.contains(&cursor) {
            return;
        }
        // Another button in the same row, or the row that is there now.
        let row = self.cursor_row().or(row).map(|row| row.min(self.rows.len().saturating_sub(1)));
        let id = row.and_then(|row| self.rows.get(row)).map(|row| row.text.item.id);
        let stop = stops.iter().find(|stop| matches!(stop, Stop::Row(at, _) if Some(*at) == id));
        self.cursor = stop.or(stops.first()).copied();
    }

    fn move_to(&mut self, stop: Option<Stop>, cx: &mut Context<Self>) {
        let Some(stop) = stop else { return };
        self.cursor = Some(stop);
        if let Stop::Row(id, _) = stop {
            self.reveal(id);
        }
        cx.notify();
    }

    // Below the row's own button.
    fn menu_position(&self, cx: &App) -> Point<Pixels> {
        let bounds = self.scroll.bounds();
        let row = self.cursor_row().unwrap_or(0) as f32;
        point(before_end(bounds, px(40.0), cx), bounds.top() + self.scroll.offset().y + px((row + 0.5) * ROW))
    }

    pub(super) fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let modifiers = event.keystroke.modifiers;
        if modifiers.control || modifiers.alt || modifiers.platform || !self.focus.is_focused(window) {
            return;
        }
        if self.is_covered(cx) {
            match event.keystroke.key.as_str() {
                "escape" => self.close(window, cx),
                "enter" | "space" => self.uncover(cx),
                _ => return,
            }
            return cx.stop_propagation();
        }
        let stops = self.stops(cx);
        let now = self.cursor.and_then(|cursor| stops.iter().position(|stop| *stop == cursor));
        let last = stops.len() - 1;
        let is_same_line = |a: Stop, b: Stop| match (a, b) {
            (Stop::Row(a, _), Stop::Row(b, _)) => a == b,
            (a, b) => a == b,
        };
        let key = arrow_key(&event.keystroke.key, cx);
        match key {
            "escape" => self.close(window, cx),
            "tab" if modifiers.shift => {
                self.move_to(Some(stops[now.map_or(last, |now| now.checked_sub(1).unwrap_or(last))]), cx);
            }
            "tab" => self.move_to(Some(stops[now.map_or(0, |now| (now + 1) % stops.len())]), cx),
            "down" => {
                let next = |now: usize| stops[now..].iter().find(|stop| !is_same_line(**stop, stops[now]));
                self.move_to(now.map_or(Some(&stops[0]), next).copied(), cx);
            }
            "up" => {
                let above = now.and_then(|now| stops[..now].iter().rfind(|stop| !is_same_line(**stop, stops[now])));
                // From the start again.
                let first = above.and_then(|above| stops.iter().find(|stop| is_same_line(**stop, *above)));
                self.move_to(first.copied().or(now.is_none().then(|| stops[last])), cx);
            }
            "left" | "right" => {
                let step = |now: usize| if key == "left" { now.checked_sub(1) } else { Some(now + 1) };
                let next = now.and_then(|now| Some((stops[now], *stops.get(step(now)?)?)));
                self.move_to(next.filter(|(now, next)| is_same_line(*now, *next)).map(|(_, next)| next), cx);
            }
            "home" => self.move_to(Some(stops[0]), cx),
            "end" => self.move_to(Some(stops[last]), cx),
            "enter" | "space" => {
                if let Some(now) = now {
                    self.act(stops[now], self.menu_position(cx), window, cx);
                }
            }
            "delete" => self.delete(window, cx),
            "menu" => self.open_menu_by_key(window, cx),
            "f10" if modifiers.shift => self.open_menu_by_key(window, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    fn open_menu_by_key(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = self.cursor_row().and_then(|row| self.rows.get(row)) else { return };
        if row.text.kind == Kind::Finished {
            self.act(Stop::Row(row.text.item.id, Deed::More), self.menu_position(cx), window, cx);
        }
    }

    fn delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(text) = self.cursor_row().and_then(|row| self.rows.get(row)).map(|row| row.text.clone()) else {
            return;
        };
        if text.kind == Kind::Finished {
            ask_to_remove(&text.item, &self.confirm, window, cx);
        } else {
            self.act(Stop::Row(text.item.id, Deed::Cancel), Point::default(), window, cx);
        }
    }
}
