//! Selecting the text of a window with the mouse, across elements, the way a browser does it.
//!
//! While a frame is laid out, every text that may be selected leaves a [`TextItem`] in it, in
//! reading order. The window holds one selection, which names its two ends by what the texts say
//! and where they are in the tree, so that it lasts from one frame to the next.

pub(crate) mod shown;

use crate::element::PathHash;
use crate::elements::{ListState, TextLayout};
use crate::text_marks::{MarkableSpot, MarkableText, TextSpot};
use crate::{
    App, Bounds, CursorStyle, ElementId, EntityId, Hitbox, HitboxBehavior, Hsla, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, SharedString, Window, fill, point,
    px,
};
use gpui_scheduler::Instant;
use gpui_util::collections::{FxHashMap, FxHashSet};
use shown::Granularity;
use smallvec::SmallVec;
use std::{any::Any, cell::RefCell, ops::Range, rc::Rc};

// How far the mouse has to move before a press becomes a selection.
const DRAG_START: Pixels = px(3.);
// Scrolling starts this close to the edge, but only for a drag that goes towards it.
const EDGE: Pixels = px(24.);
const EDGE_START: Pixels = px(8.);
const EDGE_SPEED: f32 = 12.;
const MAX_EDGE_SPEED: f32 = 2400.;

/// A row of something that only draws the rows in view, for selecting text across them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TextRow {
    /// What the row is in, unique within the window.
    pub list: u64,
    /// The order of the rows. Numbers may be left out.
    pub index: u64,
}

// What the elements around a text say about it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct TextScope {
    area: PathHash,
    row: Option<TextRow>,
    row_path: PathHash,
    pub(crate) is_blocked: bool,
    is_deferred: bool,
    // What the texts belong to, for marks.
    pub(crate) spot: Option<TextSpot>,
}

impl Default for TextScope {
    fn default() -> Self {
        Self {
            area: PathHash::EMPTY,
            row: None,
            row_path: PathHash::EMPTY,
            is_blocked: false,
            is_deferred: false,
            spot: None,
        }
    }
}

impl TextScope {
    pub(crate) fn blocked() -> Self {
        Self { is_blocked: true, ..Self::default() }
    }

    pub(crate) fn deferred(self) -> Self {
        Self { row: None, is_deferred: true, spot: None, ..self }
    }

    // What a press on a hitbox made here does to the selection.
    fn press(self) -> TextPress {
        match (self.is_blocked, self.is_deferred) {
            (false, _) => TextPress::Selects,
            (true, false) => TextPress::Clears,
            (true, true) => TextPress::Keeps,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TextPress {
    Selects,
    Clears,
    // A menu's entry can still use the selection that it was opened for.
    Keeps,
}

#[derive(Clone)]
pub(crate) enum TextItem {
    Area(Area),
    Rows { list: u64, area: PathHash },
    Scroller(Scroller),
    Text(TextRecord),
    Markable(MarkableText),
    Spot(MarkableSpot),
}

#[derive(Clone)]
pub(crate) struct Area {
    id: PathHash,
    is_deferred: bool,
}

#[derive(Clone)]
pub(crate) struct Scroller {
    bounds: Bounds<Pixels>,
    view: EntityId,
    kind: ScrollerKind,
}

#[derive(Clone)]
pub(crate) enum ScrollerKind {
    Offset { offset: Rc<RefCell<Point<Pixels>>>, max: Pixels },
    List(ListState),
}

impl Scroller {
    fn room(&self, is_down: bool) -> Pixels {
        let (scrolled, max) = match &self.kind {
            ScrollerKind::Offset { offset, max } => (-offset.borrow().y, *max),
            ScrollerKind::List(list) => {
                let max = list.max_offset_for_scrollbar().y;
                (-list.scroll_px_offset_for_scrollbar().y, max)
            }
        };
        if is_down { max - scrolled } else { scrolled }
    }

    fn scroll_by(&self, distance: Pixels) {
        match &self.kind {
            ScrollerKind::Offset { offset, max } => {
                let mut offset = offset.borrow_mut();
                offset.y = (offset.y - distance).clamp(-*max, px(0.));
            }
            ScrollerKind::List(list) => list.scroll_by(distance),
        }
    }
}

#[derive(Clone)]
pub(crate) struct TextRecord {
    layout: TextLayout,
    key: TextKey,
    area: PathHash,
    row: Option<TextRow>,
    view: EntityId,
    hitboxes: usize,
    clip: Bounds<Pixels>,
    // The selected part of the shown text, as it was painted.
    selected: Range<usize>,
    is_reused: bool,
}

// The ids around a text, and which of the texts within them it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct TextKey {
    path: PathHash,
    nth: u32,
}

impl TextRecord {
    fn source(&self) -> Option<SharedString> {
        Some(self.layout.0.borrow().as_ref()?.source.clone())
    }

    fn bounds(&self) -> Option<Bounds<Pixels>> {
        self.layout.0.borrow().as_ref()?.bounds
    }

    fn visible(&self) -> Option<Bounds<Pixels>> {
        let visible = self.bounds()?.intersect(&self.clip);
        (!visible.is_empty()).then_some(visible)
    }

    // A point past an edge that hides some of the text stands for the last line in view.
    fn reachable(&self, at: Point<Pixels>) -> Option<Point<Pixels>> {
        let bounds = self.bounds()?;
        let Some(visible) = self.visible() else {
            return Some(at);
        };
        Some(if at.y >= visible.bottom() && visible.bottom() < bounds.bottom() {
            point(bounds.right(), visible.bottom() - px(1.))
        } else if at.y < visible.top() && visible.top() > bounds.top() {
            point(bounds.left(), visible.top())
        } else {
            at
        })
    }

    fn spot(&self, at: Point<Pixels>, granularity: Granularity) -> Option<Spot> {
        let at = self.reachable(at)?;
        let layout = self.layout.0.borrow();
        let layout = layout.as_ref()?;
        Some(Spot {
            key: self.key,
            row: self.row,
            text: layout.source.clone(),
            part: layout.part_at(at, granularity),
        })
    }
}

#[derive(Clone, Debug)]
struct Spot {
    key: TextKey,
    row: Option<TextRow>,
    text: SharedString,
    part: Range<usize>,
}

#[derive(Clone, Debug)]
enum End {
    First,
    Last,
    At(Spot),
}

struct Selected {
    area: PathHash,
    anchor: End,
    focus: End,
}

impl Selected {
    fn is_empty(&self) -> bool {
        match (&self.anchor, &self.focus) {
            (End::At(anchor), End::At(focus)) => {
                anchor.key == focus.key && anchor.part == focus.part && anchor.part.is_empty()
            }
            _ => false,
        }
    }
}

struct Drag {
    origin: Point<Pixels>,
    granularity: Granularity,
    has_moved: bool,
}

// A text that was selected when it was last drawn.
struct Seen {
    text: SharedString,
    part: Range<usize>,
    row: Option<TextRow>,
    order: usize,
    bounds: Bounds<Pixels>,
    line_height: Pixels,
}

pub(crate) struct TextSelection {
    selected: Option<Selected>,
    drag: Option<Drag>,
    pressed_area: Option<PathHash>,
    pub(crate) color: Hsla,
    seen: FxHashMap<TextKey, Seen>,
    counts: FxHashMap<PathHash, u32>,
    is_collecting: bool,
    is_scrolling: bool,
    pub(crate) holds_click: bool,
}

impl Default for TextSelection {
    fn default() -> Self {
        Self {
            selected: None,
            drag: None,
            pressed_area: None,
            color: Hsla { h: 0.6, s: 1., l: 0.5, a: 0.4 },
            seen: FxHashMap::default(),
            counts: FxHashMap::default(),
            is_collecting: false,
            is_scrolling: false,
            holds_click: false,
        }
    }
}

// Where an end is in a frame: at a text, or in front of it when the end itself isn't drawn.
type Place = (usize, usize);
type Views = SmallVec<[EntityId; 4]>;

struct Changed;

impl TextSelection {
    // Finds the selection in a frame. Texts laid out for the frame get their part, and the views
    // of those that are painted already come back if they need another.
    fn place(&mut self, items: &mut [TextItem], mouse: Point<Pixels>) -> Result<Views, Changed> {
        let mut views = Views::new();
        let Some(selected) = &mut self.selected else {
            return Ok(views);
        };
        let area = selected.area;
        let is_there = |item: &TextItem| matches!(item, TextItem::Area(found) if found.id == area);
        if area != PathHash::EMPTY && !items.iter().any(is_there) {
            return Err(Changed);
        }
        number(items, &mut self.counts);
        if let Some(drag) = self.drag.as_ref().filter(|drag| drag.has_moved)
            && let Some(record) = nearest(items, area, mouse)
            && let Some(spot) = record.spot(mouse, drag.granularity)
        {
            selected.focus = End::At(spot);
        }
        let (from, to) = ends(selected, items)?;
        // Rows may have been added or removed in front of an end.
        for end in [&mut selected.anchor, &mut selected.focus] {
            if let End::At(spot) = end
                && let Some(record) = records(items).find(|record| record.key == spot.key)
            {
                spot.row = record.row;
            }
        }

        for (index, item) in items.iter_mut().enumerate() {
            let TextItem::Text(record) = item else {
                continue;
            };
            let is_within = record.area == area && from.0 <= index && index <= to.0;
            let layout = record.layout.0.borrow();
            let mut part = 0..0;
            if is_within && let Some(layout) = layout.as_ref() {
                let start = if index == from.0 { from.1 } else { 0 };
                let len = layout.source.len();
                let end = if index == to.0 { to.1.min(len) } else { len };
                if start < end {
                    part = start..end;
                }
                if let Some(seen) = self.seen.get(&record.key)
                    && seen.text != layout.source
                {
                    return Err(Changed);
                }
            }
            let mut shown = 0..0;
            if let Some(layout) = layout.as_ref().filter(|_| !part.is_empty()) {
                shown = layout.to_shown(part.clone());
                self.seen.insert(
                    record.key,
                    Seen {
                        text: layout.source.clone(),
                        part,
                        row: record.row,
                        order: index,
                        bounds: layout.bounds.unwrap_or_default(),
                        line_height: layout.line_height,
                    },
                );
            } else if !self.seen.is_empty() {
                self.seen.remove(&record.key);
            }
            drop(layout);
            if !record.is_reused {
                record.selected = shown;
            } else if record.selected != shown && !views.contains(&record.view) {
                views.push(record.view);
            }
        }
        Ok(views)
    }

    fn drop_selected(&mut self) {
        self.selected = None;
        self.drag = None;
        self.seen.clear();
    }

    // The selected text of a frame, with the rows in between that were seen but aren't drawn now.
    fn text(&self, items: &[TextItem]) -> String {
        let Some(selected) = &self.selected else {
            return String::new();
        };
        let (Ok(anchor), Ok(focus)) = (find(&selected.anchor, items), find(&selected.focus, items))
        else {
            return String::new();
        };
        let row = |end: &End| match end {
            End::At(spot) => spot.row,
            End::First | End::Last => None,
        };
        let index = |end| row(end).map_or(0, |row| row.index);
        let (from, to) = (&selected.anchor, &selected.focus);
        let is_forward =
            (anchor.0, anchor.1.start, index(from)) <= (focus.0, focus.1.start, index(to));
        let (from, to) = if is_forward { (from, to) } else { (to, from) };

        let mut drawn = FxHashSet::default();
        let mut parts = Vec::new();
        for (index, item) in items.iter().enumerate() {
            if let TextItem::Text(record) = item {
                drawn.insert(record.key);
                if let Some(seen) = self.seen.get(&record.key) {
                    parts.push(((index, 1, 0, 0), seen, seen.part.clone()));
                }
            }
        }
        for (key, seen) in &self.seen {
            let Some(own) = seen.row.filter(|_| !drawn.contains(key)) else {
                continue;
            };
            let is_past = |end: &End, is_past: fn(&u64, &u64) -> bool| {
                row(end).is_some_and(|end| end.list == own.list && is_past(&own.index, &end.index))
            };
            let Ok(place) = place_of_row(items, own) else {
                continue;
            };
            if is_past(from, u64::lt) || is_past(to, u64::gt) {
                continue;
            }
            let mut part = seen.part.clone();
            if let End::At(spot) = from
                && spot.key == *key
            {
                part.start = spot.part.start;
            }
            if let End::At(spot) = to
                && spot.key == *key
            {
                part.end = spot.part.end;
            }
            parts.push(((place, 0, own.index, seen.order), seen, part));
        }
        parts.sort_by_key(|(order, ..)| *order);

        let mut text = String::new();
        let mut last: Option<&Seen> = None;
        for (_, seen, part) in &parts {
            let Some(part) = seen.text.get(part.clone()).filter(|part| !part.is_empty()) else {
                continue;
            };
            if let Some(last) = last {
                if !is_beside(last, seen) {
                    text.push('\n');
                } else if !text.ends_with(char::is_whitespace)
                    && !part.starts_with(char::is_whitespace)
                {
                    text.push(' ');
                }
            }
            text.push_str(part);
            last = Some(seen);
        }
        text
    }
}

// Whether two texts are parts of one line, such as the name and the date above a comment.
fn is_beside(last: &Seen, next: &Seen) -> bool {
    let (a, b) = (last.bounds, next.bounds);
    let middle = b.top() + next.line_height / 2.;
    let is_level = a.bottom() - last.line_height < middle && middle < a.bottom();
    last.row == next.row && is_level && b.left() >= a.right() - px(1.)
}

fn number(items: &mut [TextItem], counts: &mut FxHashMap<PathHash, u32>) {
    counts.clear();
    for item in items {
        if let TextItem::Text(record) = item {
            let count = counts.entry(record.key.path).or_default();
            record.key.nth = *count;
            *count += 1;
        }
    }
}

fn records(items: &[TextItem]) -> impl DoubleEndedIterator<Item = &TextRecord> {
    items.iter().filter_map(|item| match item {
        TextItem::Text(record) => Some(record),
        _ => None,
    })
}

// Above or below counts for more than to the side: next to a short line, that line is meant.
fn nearest(items: &[TextItem], area: PathHash, at: Point<Pixels>) -> Option<&TextRecord> {
    let mut best = None;
    for record in records(items).filter(|record| record.area == area) {
        let Some(bounds) = record.visible() else {
            continue;
        };
        let beside = (bounds.left() - at.x).max(at.x - bounds.right()).max(px(0.));
        let away = (bounds.top() - at.y).max(at.y - bounds.bottom()).max(px(0.));
        let distance = beside + away * 8.;
        if best.is_none_or(|(least, _)| distance < least) {
            best = Some((distance, record));
        }
    }
    best.map(|(_, record)| record)
}

fn place_of_row(items: &[TextItem], row: TextRow) -> Result<usize, Changed> {
    let mut place = None;
    for (index, item) in items.iter().enumerate() {
        match item {
            TextItem::Rows { list, .. } if *list == row.list => place = Some(index + 1),
            TextItem::Text(record) => match record.row.filter(|own| own.list == row.list) {
                Some(own) if own.index > row.index => return Ok(index),
                // The row is there, but not the text.
                Some(own) if own.index == row.index => return Err(Changed),
                Some(_) => place = Some(index + 1),
                None => {}
            },
            _ => {}
        }
    }
    place.ok_or(Changed)
}

fn find(end: &End, items: &[TextItem]) -> Result<(usize, Range<usize>), Changed> {
    let spot = match end {
        End::First => return Ok((0, 0..0)),
        End::Last => return Ok((items.len(), 0..0)),
        End::At(spot) => spot,
    };
    let found = items.iter().enumerate().find_map(|(index, item)| match item {
        TextItem::Text(record) if record.key == spot.key => Some((index, record)),
        _ => None,
    });
    match (found, spot.row) {
        (Some((index, record)), _) => match record.source() {
            Some(text) if text == spot.text => Ok((index, spot.part.clone())),
            _ => Err(Changed),
        },
        (None, Some(row)) => Ok((place_of_row(items, row)?, 0..0)),
        (None, None) => Err(Changed),
    }
}

fn ends(selected: &Selected, items: &[TextItem]) -> Result<(Place, Place), Changed> {
    let (anchor, focus) = (find(&selected.anchor, items)?, find(&selected.focus, items)?);
    let from = (anchor.0, anchor.1.start).min((focus.0, focus.1.start));
    let to = (anchor.0, anchor.1.end).max((focus.0, focus.1.end));
    Ok((from, to))
}

fn is_at(hitbox: &Hitbox, at: Point<Pixels>) -> bool {
    hitbox.bounds.contains(&at) && hitbox.content_mask.bounds.contains(&at)
}

impl Window {
    /// The color behind selected text.
    pub fn set_text_selection_color(&mut self, color: Hsla) {
        self.text_selection.color = color;
    }

    /// Whether any text is selected.
    pub fn has_text_selection(&self) -> bool {
        let selected = &self.text_selection.selected;
        selected.as_ref().is_some_and(|selected| !selected.is_empty())
    }

    /// Whether the point is on selected text.
    pub fn is_text_selected_at(&self, position: Point<Pixels>) -> bool {
        let Some(record) = self.text_at(position).filter(|_| self.has_text_selection()) else {
            return false;
        };
        let layout = record.layout.0.borrow();
        let mut is_selected = false;
        if let Some(layout) = layout.as_ref() {
            let selected = record.selected.clone();
            layout.each_box(selected, |bounds| is_selected |= bounds.contains(&position));
        }
        is_selected
    }

    /// Deselects the text.
    pub fn clear_text_selection(&mut self, cx: &mut App) {
        if self.text_selection.selected.is_none() {
            return;
        }
        self.text_selection.drop_selected();
        let mut views = Views::new();
        for record in records(&self.rendered_frame.text_items) {
            if !record.selected.is_empty() && !views.contains(&record.view) {
                views.push(record.view);
            }
        }
        views.into_iter().for_each(|view| cx.notify(view));
    }

    /// Selects all the text of the area that was last pressed: what is inside of a
    /// [`text_area`](crate::InteractiveElement::text_area), or the rest of the window. An area that
    /// is drawn on top, such as a dialog, goes first.
    pub fn select_all_text(&mut self, cx: &mut App) {
        let areas = self.rendered_frame.text_items.iter().filter_map(|item| match item {
            TextItem::Area(area) => Some(area),
            _ => None,
        });
        let pressed = self.text_selection.pressed_area;
        let pressed = areas.clone().find(|area| Some(area.id) == pressed);
        let on_top = areas.clone().rfind(|area| area.is_deferred);
        let area = match (pressed, on_top) {
            (Some(pressed), Some(on_top)) if !pressed.is_deferred => Some(on_top),
            (None, Some(on_top)) => Some(on_top),
            (pressed, _) => pressed.or_else(|| areas.clone().next()),
        };
        let area = area.map_or(PathHash::EMPTY, |area| area.id);
        self.text_selection.drop_selected();
        if records(&self.rendered_frame.text_items).any(|record| record.area == area) {
            let (anchor, focus) = (End::First, End::Last);
            self.text_selection.selected = Some(Selected { area, anchor, focus });
        }
        self.update_selected_text(cx);
        self.refresh();
    }

    /// Hands over the selected text, with line breaks between separate blocks. Rows of a list that
    /// aren't in view are drawn for it first.
    pub fn copy_selected_text(
        &mut self,
        cx: &mut App,
        copy: impl FnOnce(String, &mut Window, &mut App) + 'static,
    ) {
        if !self.has_text_selection() {
            return;
        }
        // The views that are being updated have to be done first.
        self.defer(cx, move |window, cx| {
            let area = window.text_selection.selected.as_ref().map(|selected| selected.area);
            let mut items = window.rendered_frame.text_items.iter();
            let has_rows = items
                .any(|item| matches!(item, TextItem::Rows { area: own, .. } if Some(*own) == area));
            if has_rows {
                window.text_selection.is_collecting = true;
                window.refresh();
                window.draw(cx).clear(cx);
                window.text_selection.is_collecting = false;
                window.refresh();
            }
            let text = window.text_selection.text(&window.rendered_frame.text_items);
            if !text.is_empty() {
                copy(text, window, cx);
            }
        });
    }

    /// Marks where the rows of something that only draws the rows in view begin.
    pub fn insert_text_rows(&mut self, list: u64) {
        if !self.text_scope.is_blocked {
            let area = self.text_scope.area;
            self.next_frame.text_items.push(TextItem::Rows { list, area });
        }
    }

    /// Makes the text drawn by `f` a part of the row.
    pub fn with_text_row<R>(&mut self, row: TextRow, f: impl FnOnce(&mut Self) -> R) -> R {
        let scope = self.text_scope;
        self.text_scope.row = Some(row);
        self.text_scope.row_path = self.element_id_stack.hash();
        let result = f(self);
        self.text_scope = scope;
        result
    }

    /// Whether the text and the hitboxes made by `f` take part in selecting text. Something that is
    /// pressed and dragged for another reason doesn't.
    pub fn with_selectable_text<R>(
        &mut self,
        is_selectable: bool,
        f: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let scope = self.text_scope;
        self.text_scope.is_blocked = !is_selectable;
        let result = f(self);
        self.text_scope = scope;
        result
    }

    /// Whether the text of a row is needed though it isn't in view.
    pub fn wants_text_row(&self, row: TextRow) -> bool {
        let Some(selected) = &self.text_selection.selected else {
            return false;
        };
        if !self.text_selection.is_collecting || self.text_scope.is_blocked {
            return false;
        }
        let own = |end: &End| match end {
            End::At(Spot { row: Some(end), .. }) if end.list == row.list => Some(end.index),
            _ => None,
        };
        match (own(&selected.anchor), own(&selected.focus)) {
            (Some(a), Some(b)) => (a.min(b)..=a.max(b)).contains(&row.index),
            // The other end is in front of the rows or behind them, and only a frame tells which.
            _ => selected.area == self.text_scope.area,
        }
    }

    // Moves the texts since `start` that come before `middle` behind the rest.
    pub(crate) fn swap_text_items(&mut self, start: usize, middle: usize) {
        self.next_frame.text_items[start..].rotate_left(middle - start);
    }

    pub(crate) fn text_item_count(&self) -> usize {
        self.next_frame.text_items.len()
    }

    pub(crate) fn insert_text_area(&mut self, id: &ElementId) {
        let id = self.element_id_stack.hash().extend(id);
        self.text_scope.area = id;
        self.text_scope.row = None;
        let is_deferred = self.text_scope.is_deferred;
        self.next_frame.text_items.push(TextItem::Area(Area { id, is_deferred }));
    }

    pub(crate) fn insert_text_scroller(&mut self, bounds: Bounds<Pixels>, kind: ScrollerKind) {
        let bounds = bounds.intersect(&self.content_mask().bounds);
        let view = self.current_view();
        self.next_frame.text_items.push(TextItem::Scroller(Scroller { bounds, view, kind }));
    }

    // Returns where the text is in the frame's list.
    pub(crate) fn insert_text(&mut self, layout: &TextLayout) -> Option<usize> {
        if self.text_scope.is_blocked || self.element_opacity == 0. {
            return None;
        }
        let mut path = self.element_id_stack.hash();
        // Rows without an id of their own are told apart by their number.
        if let Some(row) = self.text_scope.row.filter(|_| path == self.text_scope.row_path) {
            path = path.extend(&ElementId::Integer(row.index));
        }
        let record = TextRecord {
            layout: layout.clone(),
            key: TextKey { path, nth: 0 },
            area: self.text_scope.area,
            row: self.text_scope.row,
            view: self.current_view(),
            hitboxes: self.next_frame.hitboxes.len(),
            clip: self.content_mask().bounds,
            selected: 0..0,
            is_reused: false,
        };
        self.next_frame.text_items.push(TextItem::Text(record));
        Some(self.next_frame.text_items.len() - 1)
    }

    pub(crate) fn reuse_text_items(&mut self, range: Range<usize>, hitboxes: Range<usize>) {
        let shift = |index: usize| index - hitboxes.start + self.next_frame.hitboxes.len();
        let reused = self.rendered_frame.text_items[range].iter().map(|item| {
            let mut item = item.clone();
            match &mut item {
                TextItem::Text(record) => {
                    record.hitboxes = shift(record.hitboxes);
                    record.is_reused = true;
                }
                TextItem::Area(_)
                | TextItem::Rows { .. }
                | TextItem::Scroller(_)
                | TextItem::Markable(_)
                | TextItem::Spot(_) => {}
            }
            item
        });
        self.next_frame.text_items.extend(reused);
    }

    pub(crate) fn selected_part(&self, index: usize) -> Option<Range<usize>> {
        self.text_selection.selected.as_ref()?;
        match self.next_frame.text_items.get(index)? {
            TextItem::Text(record) => Some(record.selected.clone()).filter(|part| !part.is_empty()),
            _ => None,
        }
    }

    pub(crate) fn paint_selected_part(&mut self, layout: &TextLayout, part: Range<usize>) {
        let color = self.text_selection.color;
        if let Some(layout) = layout.0.borrow().as_ref() {
            layout.each_box(part, |bounds| self.paint_quad(fill(bounds, color)));
        }
    }

    // Between laying out a frame and painting it.
    pub(crate) fn place_selected_text(&mut self) {
        if self.text_selection.selected.is_none() {
            return;
        }
        let mouse = self.mouse_position();
        let views = match self.text_selection.place(&mut self.next_frame.text_items, mouse) {
            Ok(views) => views,
            Err(Changed) => {
                self.text_selection.drop_selected();
                let mut views = Views::new();
                for item in &mut self.next_frame.text_items {
                    let TextItem::Text(record) = item else {
                        continue;
                    };
                    if !record.is_reused {
                        record.selected = 0..0;
                    } else if !record.selected.is_empty() && !views.contains(&record.view) {
                        views.push(record.view);
                    }
                }
                views
            }
        };
        if !views.is_empty() {
            self.on_next_frame(move |_, cx| views.into_iter().for_each(|view| cx.notify(view)));
        }
    }

    // After an event, for the frame that is on the screen.
    fn update_selected_text(&mut self, cx: &mut App) {
        let mouse = self.mouse_position();
        for item in &mut self.rendered_frame.text_items {
            if let TextItem::Text(record) = item {
                record.is_reused = true;
            }
        }
        match self.text_selection.place(&mut self.rendered_frame.text_items, mouse) {
            Ok(views) => views.into_iter().for_each(|view| cx.notify(view)),
            Err(Changed) => self.clear_text_selection(cx),
        }
    }

    /// Whether something that is drawn on top of everything else keeps the mouse from all of the
    /// area, such as a dialog.
    pub fn is_covered(&self, area: Bounds<Pixels>) -> bool {
        self.rendered_frame.hitboxes.iter().any(|hitbox| {
            hitbox.behavior == HitboxBehavior::BlockMouse
                && hitbox.text_scope.is_deferred
                && hitbox.bounds.intersect(&area) == area
        })
    }

    fn text_at(&self, at: Point<Pixels>) -> Option<&TextRecord> {
        let record = records(&self.rendered_frame.text_items).rev().find(|record| {
            record.clip.contains(&at) && record.bounds().is_some_and(|bounds| bounds.contains(&at))
        })?;
        let mut above = self.rendered_frame.hitboxes.iter().skip(record.hitboxes);
        let is_covered = above.any(|hitbox| {
            let is_cover =
                hitbox.behavior != HitboxBehavior::Normal || hitbox.text_scope.is_blocked;
            is_cover && is_at(hitbox, at)
        });
        (!is_covered).then_some(record)
    }

    pub(crate) fn is_text_cursor_wanted(&self) -> bool {
        self.text_at(self.mouse_position()).is_some()
    }

    pub(crate) fn is_selecting_text(&self) -> bool {
        let drag = &self.text_selection.drag;
        drag.as_ref().is_some_and(|drag| drag.has_moved)
    }

    pub(crate) fn start_text_event(&mut self, event: &dyn Any, cx: &mut App) {
        if let Some(event) = event.downcast_ref::<MouseDownEvent>()
            && event.button == MouseButton::Left
            && !(event.modifiers.shift && self.has_text_selection())
            && self.text_press(event.position).0 != TextPress::Keeps
        {
            self.clear_text_selection(cx);
        } else if let Some(event) = event.downcast_ref::<MouseUpEvent>()
            && event.button == MouseButton::Left
            && let Some(drag) = self.text_selection.drag.take()
        {
            // The press on a link was for the text, unless nothing came of it.
            self.text_selection.holds_click = drag.has_moved && self.has_text_selection();
            if !self.has_text_selection() {
                self.text_selection.drop_selected();
            }
        }
    }

    pub(crate) fn finish_text_event(&mut self, event: &dyn Any, cx: &mut App) {
        if let Some(event) = event.downcast_ref::<MouseDownEvent>() {
            if event.button == MouseButton::Left {
                self.press_text(event, cx);
            }
        } else if let Some(event) = event.downcast_ref::<MouseMoveEvent>() {
            if event.pressed_button != Some(MouseButton::Left)
                || self.captured_hitbox().is_some()
                || cx.has_active_drag()
            {
                self.text_selection.drag = None;
            }
            let Some(drag) = &mut self.text_selection.drag else {
                return;
            };
            let moved = event.position - drag.origin;
            drag.has_moved |= moved.x.abs().max(moved.y.abs()) >= DRAG_START;
            if drag.has_moved {
                self.update_selected_text(cx);
                self.scroll_to_mouse(cx);
            }
        } else if event.is::<MouseUpEvent>() {
            self.text_selection.holds_click = false;
        }
    }

    // What a press does, and the area that it is in.
    fn text_press(&self, at: Point<Pixels>) -> (TextPress, PathHash) {
        if let Some(record) = self.text_at(at) {
            return (TextPress::Selects, record.area);
        }
        let top = self.rendered_frame.hitboxes.iter().rfind(|hitbox| is_at(hitbox, at));
        let mut scope = top.map_or_else(TextScope::default, |hitbox| hitbox.text_scope);
        // What has a cursor of its own does something else.
        let cursor = self.rendered_frame.cursor_style(self);
        scope.is_blocked |= cursor.is_some_and(|cursor| cursor != CursorStyle::Arrow);
        (scope.press(), scope.area)
    }

    fn press_text(&mut self, event: &MouseDownEvent, cx: &mut App) {
        let at = event.position;
        let (press, area) = self.text_press(at);
        if press == TextPress::Keeps {
            return;
        }
        self.text_selection.pressed_area = Some(area);
        if press == TextPress::Clears
            || cx.has_active_drag()
            || self.captured_hitbox().is_some()
            || self.last_input_was_touch()
        {
            return;
        }
        let is_on_text = self.text_at(at).is_some();
        let extends = event.modifiers.shift && self.has_text_selection();
        let granularity = match event.click_count {
            _ if !is_on_text || extends => Granularity::Character,
            2 => Granularity::Word,
            count if count > 2 => Granularity::Paragraph,
            _ => Granularity::Character,
        };
        number(&mut self.rendered_frame.text_items, &mut self.text_selection.counts);
        let area = match &self.text_selection.selected {
            Some(selected) if extends => selected.area,
            _ => area,
        };
        let spot = nearest(&self.rendered_frame.text_items, area, at)
            .and_then(|record| record.spot(at, granularity));
        let Some(spot) = spot else {
            return;
        };
        self.text_selection.drag = Some(Drag {
            origin: at,
            granularity,
            has_moved: extends || granularity != Granularity::Character,
        });
        let focus = End::At(spot);
        match &mut self.text_selection.selected {
            Some(selected) if extends => selected.focus = focus,
            selected => {
                let anchor = focus.clone();
                *selected = Some(Selected { area, anchor, focus });
            }
        }
        self.update_selected_text(cx);
    }

    // How fast to scroll for a drag that is at the edge of what it started in.
    fn edge_scroll(&self) -> Option<(Scroller, f32)> {
        let drag = self.text_selection.drag.as_ref().filter(|drag| drag.has_moved)?;
        let mouse = self.mouse_position();
        let moved = mouse.y - drag.origin.y;
        let is_down = moved > px(0.);
        if moved.abs() < EDGE_START {
            return None;
        }
        self.rendered_frame.text_items.iter().rev().find_map(|item| {
            let TextItem::Scroller(scroller) = item else {
                return None;
            };
            let bounds = scroller.bounds;
            let past = if is_down {
                mouse.y - (bounds.bottom() - EDGE)
            } else {
                bounds.top() + EDGE - mouse.y
            };
            if !bounds.contains(&drag.origin) || past <= px(0.) || scroller.room(is_down) < px(1.) {
                return None;
            }
            let speed = (f32::from(past) * EDGE_SPEED).min(MAX_EDGE_SPEED);
            Some((scroller.clone(), if is_down { speed } else { -speed }))
        })
    }

    fn scroll_to_mouse(&mut self, cx: &mut App) {
        if !self.text_selection.is_scrolling && self.edge_scroll().is_some() {
            self.text_selection.is_scrolling = true;
            self.step_edge_scroll(cx.background_executor().now());
        }
    }

    fn step_edge_scroll(&self, last: Instant) {
        self.on_next_frame(move |window, cx| {
            let Some((scroller, speed)) = window.edge_scroll() else {
                window.text_selection.is_scrolling = false;
                return;
            };
            let now = cx.background_executor().now();
            // A frame that took long isn't made up for with a jump.
            let seconds = now.duration_since(last).as_secs_f32().min(0.05);
            scroller.scroll_by(window.pixel_snap(px(speed * seconds)));
            cx.notify(scroller.view);
            window.step_edge_scroll(now);
        });
    }
}
