//! The edits of Android's `InputConnection`, on a field that knows the ones of macOS. Offsets count UTF-16.

use gpui::PlatformInputHandler;
use std::ops::Range;

/// A text field.
pub(crate) trait Field {
    fn selection(&mut self) -> Option<Range<usize>>;
    /// The text that a keyboard is still working on.
    fn composition(&mut self) -> Option<Range<usize>>;
    fn length(&mut self) -> usize;
    fn text(&mut self, range: Range<usize>) -> String;
    /// Without a range it replaces the composition, or else the selection. The cursor goes behind the text.
    fn replace(&mut self, range: Option<Range<usize>>, text: &str);
    /// Like `replace`, but the text becomes the composition. `selection` counts from its start.
    fn compose(&mut self, range: Option<Range<usize>>, text: &str, selection: Range<usize>);
    fn finish_composition(&mut self);
    fn select(&mut self, range: Range<usize>);
}

impl Field for PlatformInputHandler {
    fn selection(&mut self) -> Option<Range<usize>> {
        self.selected_text_range(false).map(|selection| selection.range)
    }

    fn composition(&mut self) -> Option<Range<usize>> {
        self.marked_text_range().filter(|range| !range.is_empty())
    }

    fn length(&mut self) -> usize {
        self.text_length_utf16().unwrap_or(0)
    }

    fn text(&mut self, range: Range<usize>) -> String {
        self.text_for_range(range, &mut None).unwrap_or_default()
    }

    fn replace(&mut self, range: Option<Range<usize>>, text: &str) {
        self.replace_text_in_range(range, text);
    }

    fn compose(&mut self, range: Option<Range<usize>>, text: &str, selection: Range<usize>) {
        self.replace_and_mark_text_in_range(range, text, Some(selection));
    }

    fn finish_composition(&mut self) {
        self.unmark_text();
    }

    fn select(&mut self, range: Range<usize>) {
        self.set_selected_text_range(range);
    }
}

fn utf16_length(text: &str) -> usize {
    text.encode_utf16().count()
}

/// Android counts a positive cursor from the end of the text, where 1 is right behind it, and others from its start.
fn cursor_offset(start: usize, length: usize, cursor: i32) -> i64 {
    let start = start as i64;
    if cursor > 0 { start + length as i64 + i64::from(cursor) - 1 } else { start + i64::from(cursor) }
}

/// Selection, composition (-1 without one) and length.
pub(crate) fn state(field: &mut impl Field) -> Option<[i32; 5]> {
    let selection = field.selection()?;
    let offset = |offset: usize| i32::try_from(offset).unwrap_or(i32::MAX);
    let (start, end) = field.composition().map_or((-1, -1), |range| (offset(range.start), offset(range.end)));
    Some([offset(selection.start), offset(selection.end), start, end, offset(field.length())])
}

pub(crate) fn commit(field: &mut impl Field, text: &str, cursor: i32) {
    let Some(replaced) = field.composition().or_else(|| field.selection()) else {
        return;
    };
    field.replace(None, text);
    if cursor != 1 {
        let target = cursor_offset(replaced.start, utf16_length(text), cursor);
        let target = target.clamp(0, field.length() as i64) as usize;
        field.select(target..target);
    }
}

pub(crate) fn compose(field: &mut impl Field, text: &str, cursor: i32) {
    if text.is_empty() {
        commit(field, text, 1);
        return;
    }
    let length = utf16_length(text);
    // Outside of the composition isn't possible, and keyboards don't ask for it.
    let cursor = cursor_offset(0, length, cursor).clamp(0, length as i64) as usize;
    field.compose(None, text, cursor..cursor);
}

/// Turns text that is there already into the composition.
pub(crate) fn compose_region(field: &mut impl Field, start: i32, end: i32) {
    let Some(selection) = field.selection() else {
        return;
    };
    let length = field.length();
    let offset = |offset: i32| usize::try_from(offset).unwrap_or(0).min(length);
    let region = offset(start.min(end))..offset(start.max(end));
    if region.is_empty() {
        field.finish_composition();
        return;
    }
    compose_again(field, region, selection);
}

fn compose_again(field: &mut impl Field, region: Range<usize>, selection: Range<usize>) {
    let text = field.text(region.clone());
    let inside = |offset: usize| offset.clamp(region.start, region.end) - region.start;
    let shown = inside(selection.start)..inside(selection.end);
    let is_inside = region.start + shown.start == selection.start && region.start + shown.end == selection.end;
    field.compose(Some(region), &text, shown);
    if !is_inside {
        field.select(selection);
    }
}

/// Deletes around the selection and the composition, which both stay.
pub(crate) fn delete_around(field: &mut impl Field, before: i32, after: i32, in_code_points: bool) {
    let Some(mut selection) = field.selection() else {
        return;
    };
    let mut composition = field.composition();
    let start = composition.as_ref().map_or(selection.start, |range| range.start.min(selection.start));
    let end = composition.as_ref().map_or(selection.end, |range| range.end.max(selection.end));
    let count = |count: i32| usize::try_from(count).unwrap_or(0);

    let length = field.length();
    let text_after = field.text(end..length);
    let deleted_after = units(text_after.chars(), count(after), in_code_points);
    if deleted_after > 0 {
        field.replace(Some(end..end + deleted_after), "");
    }
    let text_before = field.text(0..start);
    let deleted_before = units(text_before.chars().rev(), count(before), in_code_points);
    if deleted_before > 0 {
        field.replace(Some(start - deleted_before..start), "");
    }
    if deleted_before + deleted_after == 0 {
        return;
    }

    selection = selection.start - deleted_before..selection.end - deleted_before;
    if let Some(range) = &mut composition {
        *range = range.start - deleted_before..range.end - deleted_before;
        compose_again(field, range.clone(), selection.clone());
    }
    if field.selection() != Some(selection.clone()) {
        field.select(selection);
    }
}

/// How many UTF-16 units the first `count` units or characters take, without cutting a character in half.
fn units(characters: impl Iterator<Item = char>, count: usize, in_code_points: bool) -> usize {
    let mut taken = 0;
    for (index, character) in characters.enumerate() {
        let is_enough = if in_code_points { index >= count } else { taken >= count };
        if is_enough {
            break;
        }
        taken += character.len_utf16();
    }
    taken
}

pub(crate) fn select(field: &mut impl Field, start: i32, end: i32) {
    let length = field.length();
    let offset = |offset: i32| usize::try_from(offset).unwrap_or(0).min(length);
    field.select(offset(start.min(end))..offset(start.max(end)));
}

pub(crate) fn text(field: &mut impl Field, start: i32, end: i32) -> String {
    let length = field.length();
    let offset = |offset: i32| usize::try_from(offset).unwrap_or(0).min(length);
    let (start, end) = (offset(start), offset(end));
    if start >= end { String::new() } else { field.text(start..end) }
}
