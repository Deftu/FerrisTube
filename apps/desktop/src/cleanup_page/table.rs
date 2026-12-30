use std::ops::RangeInclusive;

use gpui::{ScrollStrategy, UniformListScrollHandle};

// The rows of a list, which of them are shown and in what order, and which are selected.
pub struct Table<T> {
    // In the order that YouTube sent them.
    pub lines: Vec<Line<T>>,
    // Places in `lines`.
    shown: Vec<usize>,
    selected: usize,
    // These are places in `shown`. A range goes from the anchor to the cursor.
    anchor: usize,
    cursor: usize,
    has_range: bool,
    pub scroll: UniformListScrollHandle,
}

pub struct Line<T> {
    pub row: T,
    is_selected: bool,
}

impl<T> Table<T> {
    pub fn new() -> Self {
        Self {
            lines: Vec::new(),
            shown: Vec::new(),
            selected: 0,
            anchor: 0,
            cursor: 0,
            has_range: false,
            scroll: UniformListScrollHandle::new(),
        }
    }

    pub fn add(&mut self, rows: impl IntoIterator<Item = T>) {
        self.lines.extend(rows.into_iter().map(|row| Line { row, is_selected: false }));
    }

    // Only what is on screen can be selected, so that nothing is removed unseen.
    pub fn show(&mut self, places: Vec<usize>) {
        let kept = self.shown.get(self.cursor).copied();
        let mut is_shown = vec![false; self.lines.len()];
        for place in &places {
            is_shown[*place] = true;
        }
        for (line, is_shown) in self.lines.iter_mut().zip(is_shown) {
            line.is_selected &= is_shown;
        }
        self.cursor = kept.and_then(|kept| places.iter().position(|place| *place == kept)).unwrap_or(0);
        self.anchor = self.cursor;
        self.has_range = false;
        self.shown = places;
        self.count();
    }

    pub fn retain(&mut self, mut is_kept: impl FnMut(&T) -> bool) {
        let mut moved = Vec::with_capacity(self.lines.len());
        let mut kept = 0;
        self.lines.retain(|line| {
            let is_kept = is_kept(&line.row);
            moved.push(is_kept.then_some(kept));
            kept += usize::from(is_kept);
            is_kept
        });
        self.shown = self.shown.iter().filter_map(|place| moved[*place]).collect();
        self.cursor = self.cursor.min(self.shown.len().saturating_sub(1));
        self.anchor = self.cursor;
        self.has_range = false;
        self.count();
    }

    pub fn len(&self) -> usize {
        self.shown.len()
    }

    pub fn get(&self, at: usize) -> Option<(&T, bool)> {
        let line = &self.lines[*self.shown.get(at)?];
        Some((&line.row, line.is_selected))
    }

    pub fn shown(&self) -> impl Iterator<Item = &T> {
        self.shown.iter().map(|place| &self.lines[*place].row)
    }

    pub fn selected_as_shown(&self) -> impl Iterator<Item = &T> {
        self.shown.iter().map(|place| &self.lines[*place]).filter(|line| line.is_selected).map(|line| &line.row)
    }

    // In the order of the list, so that undoing keeps it.
    pub fn selected(&self) -> impl Iterator<Item = &T> {
        self.lines.iter().filter(|line| line.is_selected).map(|line| &line.row)
    }

    pub fn selected_count(&self) -> usize {
        self.selected
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    pub fn toggle(&mut self, at: usize) {
        let Some(place) = self.shown.get(at) else { return };
        let line = &mut self.lines[*place];
        line.is_selected = !line.is_selected;
        (self.anchor, self.cursor, self.has_range) = (at, at, false);
        self.count();
    }

    // Selects from the anchor up to here instead of up to where the range ended before.
    pub fn extend_to(&mut self, at: usize) {
        if at >= self.shown.len() {
            return;
        }
        if self.has_range {
            self.set(between(self.anchor, self.cursor), false);
        }
        self.cursor = at;
        self.has_range = true;
        self.set(between(self.anchor, at), true);
        self.count();
    }

    pub fn select_all(&mut self) {
        if let Some(last) = self.shown.len().checked_sub(1) {
            self.set(0..=last, true);
            self.has_range = false;
            self.count();
        }
    }

    pub fn clear(&mut self) {
        self.lines.iter_mut().for_each(|line| line.is_selected = false);
        self.has_range = false;
        self.count();
    }

    pub fn move_by(&mut self, step: isize, is_extending: bool) {
        let Some(last) = self.shown.len().checked_sub(1) else { return };
        let at = self.cursor.saturating_add_signed(step).min(last);
        if is_extending {
            self.extend_to(at);
        } else {
            (self.anchor, self.cursor, self.has_range) = (at, at, false);
        }
        self.scroll.scroll_to_item(at, ScrollStrategy::Nearest);
    }

    pub fn go_to_top(&mut self) {
        (self.anchor, self.cursor, self.has_range) = (0, 0, false);
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
    }

    fn set(&mut self, places: RangeInclusive<usize>, is_selected: bool) {
        for place in &self.shown[places] {
            self.lines[*place].is_selected = is_selected;
        }
    }

    fn count(&mut self) {
        self.selected = self.lines.iter().filter(|line| line.is_selected).count();
    }
}

fn between(a: usize, b: usize) -> RangeInclusive<usize> {
    a.min(b)..=a.max(b)
}
