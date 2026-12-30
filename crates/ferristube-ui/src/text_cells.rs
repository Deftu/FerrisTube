use std::ops::Range;

use gpui::{Pixels, WrappedLine, has_right_to_left, is_right_to_left};

// Where the characters of one row stand, for text with words that are read from right to left. The order of those on
// screen isn't their order in the text.
pub struct TextCells {
    // From left to right.
    cells: Vec<Cell>,
    len: usize,
}

struct Cell {
    left: Pixels,
    right: Pixels,
    text: Range<usize>,
    is_rtl: bool,
}

impl TextCells {
    // Nothing for text that is only read from left to right.
    pub fn of(line: &WrappedLine) -> Option<Self> {
        if !has_right_to_left(&line.text) {
            return None;
        }
        let glyphs = || line.runs().iter().flat_map(|run| run.glyphs.iter());
        let mut starts: Vec<_> = glyphs().map(|glyph| glyph.index).collect();
        starts.sort_unstable();
        starts.dedup();
        let end_of = |start: usize| {
            let next = starts.partition_point(|other| *other <= start);
            starts.get(next).copied().unwrap_or(line.len())
        };
        let mut cells: Vec<Cell> = Vec::with_capacity(starts.len());
        for run in line.runs() {
            let ends = run.glyphs.first().zip(run.glyphs.last());
            let runs_back = ends.is_some_and(|(first, last)| first.index > last.index);
            for glyph in run.glyphs.iter() {
                let left = glyph.position.x;
                if let Some(last) = cells.last_mut() {
                    // Several glyphs can make one character.
                    if last.text.start == glyph.index {
                        continue;
                    }
                    last.right = left;
                }
                let text = glyph.index..end_of(glyph.index);
                let is_rtl = runs_back || line.text.get(text.clone()).is_some_and(is_right_to_left);
                cells.push(Cell { left, right: line.unwrapped_layout.width, text, is_rtl });
            }
        }
        (!cells.is_empty()).then_some(Self { cells, len: line.len() })
    }

    // Of the cursor before the character at `index`, or behind the last one.
    pub fn x_of(&self, index: usize) -> Pixels {
        let cell = self.cells.iter().find(|cell| cell.text.contains(&index));
        if let Some(cell) = cell {
            return if cell.is_rtl { cell.right } else { cell.left };
        }
        let last = self.cells.iter().max_by_key(|cell| cell.text.end);
        last.map_or(Pixels::ZERO, |cell| if cell.is_rtl { cell.left } else { cell.right })
    }

    pub fn index_at(&self, x: Pixels) -> usize {
        let cell = self.cells.iter().find(|cell| x < cell.right).or(self.cells.last());
        cell.map_or(self.len, |cell| {
            let is_left = x < (cell.left + cell.right) / 2.0;
            if is_left == cell.is_rtl { cell.text.end } else { cell.text.start }
        })
    }

    // What a part of the text covers, which can be in several places.
    pub fn parts(&self, range: &Range<usize>) -> Vec<Range<Pixels>> {
        let mut parts: Vec<Range<Pixels>> = Vec::new();
        let is_in = |cell: &&Cell| cell.text.start < range.end && cell.text.end > range.start;
        for cell in self.cells.iter().filter(is_in) {
            match parts.last_mut().filter(|part| part.end == cell.left) {
                Some(part) => part.end = cell.right,
                None => parts.push(cell.left..cell.right),
            }
        }
        parts
    }
}
