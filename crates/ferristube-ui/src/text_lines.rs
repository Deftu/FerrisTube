use std::ops::Range;

use anyhow::Result;
use gpui::{App, Bounds, Font, Pixels, Point, SharedString, TextAlign, TextRun, Window, WrappedLine, point, px, size};
use unicode_segmentation::UnicodeSegmentation;

use crate::text_cells::TextCells;

// How far a selection reaches past the end of a line whose line break is selected too.
const LINE_BREAK: Pixels = px(4.0);

#[derive(Clone)]
pub struct TextLook {
    pub font: Font,
    pub font_size: Pixels,
    pub line_height: Pixels,
    // Nothing for text that stays on one line.
    pub wrap_width: Option<Pixels>,
    pub starts_right: bool,
}

pub struct TextLines {
    text: SharedString,
    look: TextLook,
    lines: Vec<WrappedLine>,
    // What is drawn below each other. A long line has several.
    rows: Vec<Row>,
}

struct Row {
    line: usize,
    line_start: usize,
    range: Range<usize>,
    // Where the row starts in its line.
    x: Pixels,
    // How far it is from the left edge.
    indent: Pixels,
    is_wrapped: bool,
    // Such a line is never wrapped into several rows: each of them is a line then.
    cells: Option<TextCells>,
}

impl TextLines {
    pub fn new(text: SharedString, look: TextLook, runs: &[TextRun], window: &Window) -> Result<Self> {
        let lines =
            window.text_system().shape_text(text.clone(), look.font_size, runs, look.wrap_width, None)?.into_vec();
        let mut rows = Vec::with_capacity(lines.len());
        let mut line_start = 0;
        for (index, line) in lines.iter().enumerate() {
            let (mut start, mut x, mut number) = (line_start, px(0.0), 0);
            let is_on_right = look.starts_right || line.is_right_to_left();
            let room = look.wrap_width.filter(|_| is_on_right);
            let indent = |number| room.map_or(px(0.0), |room| (room - line.row_width(number)).max(px(0.0)));
            for wrap in line.wrap_boundaries() {
                let Some(glyph) = line.runs().get(wrap.run_ix).and_then(|run| run.glyphs.get(wrap.glyph_ix)) else {
                    continue;
                };
                let end = line_start + glyph.index;
                rows.push(Row {
                    line: index,
                    line_start,
                    range: start..end,
                    x,
                    indent: indent(number),
                    is_wrapped: true,
                    cells: None,
                });
                (start, x, number) = (end, glyph.position.x, number + 1);
            }
            let end = line_start + line.len();
            rows.push(Row {
                line: index,
                line_start,
                range: start..end,
                x,
                indent: indent(number),
                is_wrapped: false,
                cells: TextCells::of(line).filter(|_| number == 0),
            });
            line_start = end + 1;
        }
        Ok(Self { text, look, lines, rows })
    }

    pub fn text(&self) -> &SharedString {
        &self.text
    }

    pub fn look(&self) -> &TextLook {
        &self.look
    }

    pub fn width(&self) -> Pixels {
        self.lines.iter().map(|line| line.width()).max().unwrap_or_default()
    }

    pub fn height(&self) -> Pixels {
        self.look.line_height * self.rows.len()
    }

    fn row_at(&self, index: usize) -> usize {
        self.rows.partition_point(|row| row.range.start <= index).saturating_sub(1)
    }

    fn x_in(&self, row: &Row, index: usize) -> Pixels {
        if let Some(cells) = &row.cells {
            return cells.x_of(index - row.line_start) + row.indent;
        }
        self.lines[row.line].unwrapped_layout.x_for_index(index - row.line_start) - row.x + row.indent
    }

    // The top left corner of the cursor. Between two rows it's at the start of the second one.
    pub fn position(&self, index: usize) -> Point<Pixels> {
        let number = self.row_at(index);
        let x = self.rows.get(number).map_or(px(0.0), |row| self.x_in(row, index.min(row.range.end)));
        point(x, self.look.line_height * number)
    }

    pub fn index_at(&self, position: Point<Pixels>) -> usize {
        let number = (position.y.max(px(0.0)) / self.look.line_height) as usize;
        self.index_in_row(number.min(self.rows.len().saturating_sub(1)), position.x)
    }

    fn index_in_row(&self, number: usize, x: Pixels) -> usize {
        let Some(row) = self.rows.get(number) else { return 0 };
        let x = x - row.indent;
        if let Some(cells) = &row.cells {
            return (row.line_start + cells.index_at(x)).min(row.range.end);
        }
        if x <= px(0.0) {
            return row.range.start;
        }
        let index = row.line_start + self.lines[row.line].unwrapped_layout.closest_index_for_x(row.x + x);
        let index = index.clamp(row.range.start, row.range.end);
        if index == row.range.end { self.end_of(row) } else { index }
    }

    // The end of a wrapped row is the start of the next one, so its last place is before that.
    fn end_of(&self, row: &Row) -> usize {
        let last = || self.text.get(row.range.clone())?.grapheme_indices(true).next_back();
        match last().filter(|_| row.is_wrapped) {
            Some((last, _)) => row.range.start + last,
            None => row.range.end,
        }
    }

    // The place `step` rows further down at the horizontal position `x`.
    pub fn index_in_row_from(&self, index: usize, step: isize, x: Pixels) -> usize {
        match self.row_at(index).checked_add_signed(step) {
            None => 0,
            Some(number) if number >= self.rows.len() => self.text.len(),
            Some(number) => self.index_in_row(number, x),
        }
    }

    // The first and the last place in the row around `index`.
    pub fn row_around(&self, index: usize) -> Range<usize> {
        self.rows.get(self.row_at(index)).map_or(0..0, |row| row.range.start..self.end_of(row))
    }

    pub fn areas(&self, range: &Range<usize>) -> impl Iterator<Item = Bounds<Pixels>> {
        let height = self.look.line_height;
        let (first, last) = (self.row_at(range.start), self.row_at(range.end));
        self.rows.iter().enumerate().take(last + 1).skip(first).flat_map(move |(number, row)| {
            let area = |left, right: Pixels| Bounds::new(point(left, height * number), size(right - left, height));
            if let Some(cells) = &row.cells {
                let within =
                    range.start.max(row.range.start) - row.line_start..range.end.min(row.range.end) - row.line_start;
                let parts = cells.parts(&within).into_iter();
                return parts.map(|part| area(part.start + row.indent, part.end + row.indent)).collect();
            }
            let left = self.x_in(row, range.start.max(row.range.start));
            let mut right = self.x_in(row, range.end.min(row.range.end));
            if range.end > row.range.end && !row.is_wrapped {
                right += LINE_BREAK;
            }
            vec![area(left, right)]
        })
    }

    pub fn paint(&self, origin: Point<Pixels>, window: &mut Window, cx: &mut App) {
        let height = self.look.line_height;
        for (number, row) in self.rows.iter().enumerate().filter(|(_, row)| row.range.start == row.line_start) {
            let origin = point(origin.x, origin.y + height * number);
            let align = if self.look.starts_right { TextAlign::Right } else { TextAlign::Left };
            let room = self.look.wrap_width.map(|width| Bounds::new(origin, size(width, height)));
            if let Err(error) = self.lines[row.line].paint(origin, height, align, room, window, cx) {
                log::warn!("couldn't draw the text: {error:#}");
            }
        }
    }
}
