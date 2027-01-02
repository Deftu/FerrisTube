use crate::elements::TextLayoutInner;
use crate::{
    Bounds, Pixels, Point, TextAlign, WrapBoundary, WrappedLine, point, px, size, visible_end,
};
use itertools::Itertools;
use smallvec::SmallVec;
use std::{borrow::Cow, cmp::Ordering, ops::Range};
use unicode_segmentation::{GraphemeCursor, UnicodeSegmentation};

// What a selected line break adds to the end of its row.
const LINE_BREAK: Pixels = px(4.);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Granularity {
    #[default]
    Character,
    Word,
    Paragraph,
}

// One or more glyphs that stand for the same piece of the text.
struct Cell {
    left: Pixels,
    right: Pixels,
    text: Range<usize>,
    is_rtl: bool,
}

struct Row {
    top: Pixels,
    left: Pixels,
    right: Pixels,
    cells: SmallVec<[Cell; 64]>,
    line: Range<usize>,
    ends_line: bool,
}

// Where the text that was cut to fit differs from the whole one: only what is between the two ends.
struct Cut {
    prefix: usize,
    suffix: usize,
}

impl TextLayoutInner {
    fn shown_len(&self) -> usize {
        (self.lines.iter().map(|line| line.text.len() + 1).sum::<usize>()).saturating_sub(1)
    }

    fn cut(&self) -> Option<Cut> {
        let text = self.text.as_ref();
        let mut start = 0;
        let is_whole = self.shown_len() == text.len()
            && self.lines.iter().all(|line| {
                let part = text.get(start..start + line.text.len());
                start += line.text.len() + 1;
                part == Some(line.text.as_ref())
            });
        if is_whole {
            return None;
        }
        let shown = self.lines.iter().map(|line| line.text.as_ref()).join("\n");
        let same = |(a, b): &(char, char)| a == b;
        let prefix = shown.chars().zip(text.chars()).take_while(same);
        let prefix = prefix.map(|(char, _)| char.len_utf8()).sum::<usize>();
        let rest = shown[prefix..].chars().rev().zip(text[prefix..].chars().rev());
        let suffix = rest.take_while(same).map(|(char, _)| char.len_utf8()).sum();
        Some(Cut { prefix, suffix })
    }

    // The place in the whole text for a place in the shown one.
    fn to_source(&self, index: usize) -> usize {
        let len = self.text.len();
        let index = match self.cut() {
            None => index,
            Some(cut) if index <= cut.prefix => index,
            Some(cut) => len - cut.suffix.min(self.shown_len().saturating_sub(index)),
        };
        self.stood_for(grapheme_start(&self.text, index.min(len)))
    }

    // From `text` to `source`.
    fn stood_for(&self, index: usize) -> usize {
        let Some(parts) = &self.stand_ins else {
            return index;
        };
        let next = parts.partition_point(|(own, _)| own.end <= index);
        match (parts.get(next), next.checked_sub(1).map(|last| &parts[last])) {
            (Some((own, source)), _) if own.start <= index => source.start,
            (_, Some((own, source))) => source.end + (index - own.end),
            (_, None) => index,
        }
    }

    // From `source` to `text`, with all of a part that the range only begins or ends in.
    fn standing_for(&self, range: &Range<usize>) -> Range<usize> {
        let Some(parts) = &self.stand_ins else {
            return range.clone();
        };
        let place = |index: usize, inside: fn(&Range<usize>) -> usize| {
            let next = parts.partition_point(|(_, source)| source.end <= index);
            match (parts.get(next), next.checked_sub(1).map(|last| &parts[last])) {
                (Some((own, source)), _) if source.start < index => inside(own),
                (_, Some((own, source))) => own.end + (index - source.end),
                (_, None) => index,
            }
        };
        place(range.start, |own| own.start)..place(range.end, |own| own.end)
    }

    // A part of `source` with all of the stand-ins that it touches.
    fn with_whole_parts(&self, range: Range<usize>) -> Range<usize> {
        let parts = self.stand_ins.iter().flat_map(|parts| parts.iter());
        let touched = parts.filter(|(_, part)| part.start < range.end && range.start < part.end);
        touched.fold(range.clone(), |range, (_, part)| {
            range.start.min(part.start)..range.end.max(part.end)
        })
    }

    // Parts of `text` where they are in the shown one.
    pub(crate) fn without_cut<'a, T: Copy>(
        &self,
        parts: &'a [(Range<usize>, T)],
    ) -> Cow<'a, [(Range<usize>, T)]> {
        let Some(cut) = self.cut() else {
            return Cow::Borrowed(parts);
        };
        let (len, shown) = (self.text.len(), self.shown_len());
        let place = |range: &Range<usize>| {
            if range.end <= cut.prefix {
                Some(range.clone())
            } else if range.start >= len - cut.suffix {
                Some(shown - (len - range.start)..shown - (len - range.end))
            } else {
                None
            }
        };
        parts.iter().filter_map(|(range, part)| Some((place(range)?, *part))).collect()
    }

    pub(crate) fn to_shown(&self, range: Range<usize>) -> Range<usize> {
        let mut range = range;
        self.map_to_shown([&mut range].into_iter());
        range
    }

    // The same for several ranges of the text, which is compared with the shown one only once.
    pub(crate) fn map_to_shown<'a>(&self, ranges: impl Iterator<Item = &'a mut Range<usize>>) {
        let cut = self.cut();
        if cut.is_none() && self.stand_ins.is_none() {
            return;
        }
        let (len, shown) = (self.text.len(), self.shown_len());
        let place = |cut: &Cut, index: usize, hidden: usize| {
            if index <= cut.prefix {
                index
            } else if index >= len - cut.suffix {
                shown - (len - index)
            } else {
                hidden
            }
        };
        for range in ranges {
            *range = self.standing_for(range);
            if let Some(cut) = &cut {
                let (start, end) = (cut.prefix, shown - cut.suffix);
                *range = place(cut, range.start, start)..place(cut, range.end, end);
            }
        }
    }

    // The part of the text at a point, which has no length for `Character`.
    pub(crate) fn part_at(
        &self,
        position: Point<Pixels>,
        granularity: Granularity,
    ) -> Range<usize> {
        let (caret, under) = self.hit(position);
        let (caret, under) = (self.to_source(caret), self.to_source(under));
        let text = self.source.as_ref();
        match granularity {
            Granularity::Character => caret..caret,
            Granularity::Word => {
                let words = text.split_word_bound_indices();
                let word = words.take_while(|(start, _)| *start <= under).last();
                word.map_or(caret..caret, |(start, word)| {
                    self.with_whole_parts(start..start + word.len())
                })
            }
            Granularity::Paragraph => {
                let start = text[..under].rfind('\n').map_or(0, |at| at + 1);
                let end = text[under..].find('\n').map_or(text.len(), |at| under + at);
                start..end
            }
        }
    }

    // The nearest place between two characters, and the start of the character at the point.
    fn hit(&self, position: Point<Pixels>) -> (usize, usize) {
        let Some(bounds) = self.bounds else {
            return (0, 0);
        };
        if position.y < bounds.top() {
            return (0, 0);
        }
        let mut found = None;
        self.each_row(bounds, |row| {
            if found.is_some() || position.y >= row.top + self.line_height {
                return;
            }
            let last = row.cells.len().saturating_sub(1);
            found = Some((row.line.start, row.line.start));
            for (index, cell) in row.cells.iter().enumerate() {
                if position.x < cell.right || index == last {
                    let is_left = position.x < (cell.left + cell.right) / 2.;
                    let caret =
                        if is_left != cell.is_rtl { cell.text.start } else { cell.text.end };
                    found = Some((caret, cell.text.start));
                    break;
                }
            }
        });
        let end = self.shown_len();
        found.unwrap_or((end, end))
    }

    // The boxes behind the given part of the shown text.
    pub(crate) fn each_box(&self, range: Range<usize>, mut paint: impl FnMut(Bounds<Pixels>)) {
        let Some(bounds) = self.bounds else {
            return;
        };
        self.each_row(bounds, |row| {
            let mut paint = |left: Pixels, right: Pixels| {
                paint(Bounds::new(point(left, row.top), size(right - left, self.line_height)));
            };
            let mut open: Option<(Pixels, Pixels)> = None;
            for cell in &row.cells {
                if !range.contains(&cell.text.start) {
                    if let Some((left, right)) = open.take() {
                        paint(left, right);
                    }
                    continue;
                }
                open = Some((open.map_or(cell.left, |(left, _)| left), cell.right));
            }
            if row.ends_line && range.contains(&row.line.end) {
                let is_open = open.is_some();
                let (left, right) = open.unwrap_or((row.right, row.right));
                open = Some((left, right + LINE_BREAK));
                if !is_open && row.cells.is_empty() {
                    open = Some((row.left, row.left + LINE_BREAK));
                }
            }
            if let Some((left, right)) = open {
                paint(left, right);
            }
        });
    }

    // The boxes behind several parts of the shown text, which come in its order and don't overlap.
    pub(crate) fn each_box_of<T: Copy>(
        &self,
        parts: &[(Range<usize>, T)],
        mut paint: impl FnMut(Bounds<Pixels>, T),
    ) {
        let Some(bounds) = self.bounds else {
            return;
        };
        self.each_row(bounds, |row| {
            let mut open: Option<(usize, Pixels, Pixels)> = None;
            let mut close = |open: Option<(usize, Pixels, Pixels)>| {
                if let Some((part, left, right)) = open {
                    let box_size = size(right - left, self.line_height);
                    paint(Bounds::new(point(left, row.top), box_size), parts[part].1);
                }
            };
            for cell in &row.cells {
                let at = cell.text.start;
                let index = parts.partition_point(|(part, _)| part.end <= at);
                let is_marked = parts.get(index).is_some_and(|(part, _)| part.contains(&at));
                match &mut open {
                    Some((part, _, right)) if is_marked && *part == index => *right = cell.right,
                    _ => {
                        close(open.take());
                        open = is_marked.then_some((index, cell.left, cell.right));
                    }
                }
            }
            close(open);
        });
    }

    fn each_row(&self, bounds: Bounds<Pixels>, mut visit: impl FnMut(Row)) {
        let mut top = bounds.top();
        let mut start = 0;
        for line in &self.lines {
            for row in rows(line, start, top, self.line_height, bounds, line.align(self.align)) {
                visit(row);
            }
            top += line.size(self.line_height).height;
            start += line.text.len() + 1;
        }
    }
}

fn rows(
    line: &WrappedLine,
    start: usize,
    top: Pixels,
    line_height: Pixels,
    bounds: Bounds<Pixels>,
    align: TextAlign,
) -> SmallVec<[Row; 4]> {
    let layout = &line.unwrapped_layout;
    let mut starts = layout
        .runs
        .iter()
        .flat_map(|run| run.glyphs.iter().map(|glyph| glyph.index))
        .collect::<SmallVec<[usize; 256]>>();
    starts.sort_unstable();
    starts.dedup();
    let len = line.text.len();
    let end_of = |index: usize| {
        let next = starts.partition_point(|start| *start <= index);
        starts.get(next).copied().unwrap_or(len)
    };

    let boundaries = &line.wrap_boundaries;
    let place = |WrapBoundary { run_ix, glyph_ix }: &WrapBoundary| {
        layout.runs[*run_ix].glyphs[*glyph_ix].position.x
    };
    let mut rows = SmallVec::<[Row; 4]>::new();
    let mut row_start = px(0.);
    for index in 0..=boundaries.len() {
        let row_end = boundaries.get(index).map_or(layout.width, place);
        let width = row_end - row_start;
        let left = match align {
            TextAlign::Left => bounds.left(),
            TextAlign::Center => bounds.left() + (bounds.size.width - width) / 2.,
            TextAlign::Right if line.is_rtl => bounds.right() - width,
            TextAlign::Right => {
                let end = visible_end(layout, &line.text, boundaries.get(index));
                bounds.right() - (end - row_start)
            }
        };
        rows.push(Row {
            top: top + line_height * index as f32,
            left,
            right: left + width,
            cells: SmallVec::new(),
            line: start..start + len,
            ends_line: index == boundaries.len(),
        });
        row_start = row_end;
    }

    let mut row = 0;
    let mut offset = px(0.);
    for (run_ix, run) in layout.runs.iter().enumerate() {
        let ends = run.glyphs.first().zip(run.glyphs.last());
        // Some platforms list the glyphs of such a run from its right end, which is the order of the text.
        let is_rtl = ends.is_some_and(|(first, last)| {
            first.index != last.index
                && (first.index > last.index) == (first.position.x <= last.position.x)
        });
        for (glyph_ix, glyph) in run.glyphs.iter().enumerate() {
            if boundaries.get(row) == Some(&WrapBoundary { run_ix, glyph_ix }) {
                row += 1;
                offset = glyph.position.x;
            }
            let row = &mut rows[row];
            let left = row.left + (glyph.position.x - offset);
            let right = row.right;
            let begins = start + glyph.index;
            if let Some(last) = row.cells.last_mut().filter(|last| last.text.start == begins) {
                last.left = last.left.min(left);
                continue;
            }
            row.cells.push(Cell { left, right, text: begins..start + end_of(glyph.index), is_rtl });
        }
    }
    for row in &mut rows {
        row.cells.sort_by(|a, b| a.left.partial_cmp(&b.left).unwrap_or(Ordering::Equal));
        for next in 1..row.cells.len() {
            row.cells[next - 1].right = row.cells[next].left;
        }
    }
    rows
}

fn grapheme_start(text: &str, index: usize) -> usize {
    let mut index = index;
    while !text.is_char_boundary(index) {
        index -= 1;
    }
    let mut cursor = GraphemeCursor::new(index, text.len(), true);
    match cursor.is_boundary(text, 0) {
        Ok(false) => cursor.prev_boundary(text, 0).ok().flatten().unwrap_or(0),
        _ => index,
    }
}
