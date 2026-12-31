//! Marks behind the letters that somebody looks for, wherever they are drawn.
//!
//! Views name their parts with [`text_spot`](crate::InteractiveElement::text_spot). While marks are
//! set, every text inside of one leaves itself in the frame, and whoever set them says which of its
//! letters are marked. A part that has something to find but draws no letters of it gets a frame.

use crate::elements::TextLayout;
use crate::text_selection::TextItem;
use crate::{
    BorderStyle, Bounds, Hsla, Pixels, Point, SharedString, Window, fill, outline, px, size,
};
use smallvec::SmallVec;
use std::{ops::Range, rc::Rc};

const RADIUS: Pixels = px(3.);
const BORDER: Pixels = px(1.5);
// Around a part whose letters aren't drawn.
const SPOT_RADIUS: Pixels = px(12.);
const SPOT_BORDER: Pixels = px(2.);
const SPOT_MARGIN: Pixels = px(4.);

/// A part of a view with texts in it, unique within the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TextSpot {
    /// The number of the row. Comparing it first tells most spots apart.
    pub row: u64,
    /// What the row is in.
    pub part: &'static str,
}

/// How something is marked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextMark {
    /// One of all that were found.
    Found,
    /// The one that the person is at.
    Current,
}

/// What a mark looks like.
#[derive(Clone, Copy, Debug)]
pub struct TextMarkColors {
    /// Behind the letters.
    pub fill: Hsla,
    /// Around them.
    pub border: Hsla,
}

/// Knows what is marked. Everything here is asked for each frame.
pub trait TextMarks {
    /// Goes before the texts of each frame.
    fn begin(&self);
    /// Calls `mark` for the marked letters of a text, in their order.
    fn find(&self, spot: TextSpot, text: &str, mark: &mut dyn FnMut(Range<usize>, TextMark));
    /// Whether there is anything to find in the spot, drawn or not.
    fn of_spot(&self, spot: TextSpot) -> Option<TextMark>;
    /// The colors of a mark.
    fn colors(&self, mark: TextMark) -> TextMarkColors;
}

/// Where the current mark was in the last frame.
#[derive(Clone, Copy, Debug)]
pub struct MarkedText {
    /// The letters, or the whole spot if they aren't drawn.
    pub bounds: Bounds<Pixels>,
    /// What shows of that place.
    pub clip: Bounds<Pixels>,
    /// Whether these are the letters.
    pub has_letters: bool,
}

pub(crate) type MarkedParts = SmallVec<[(Range<usize>, TextMark); 2]>;

#[derive(Clone)]
pub(crate) struct MarkableText {
    layout: TextLayout,
    spot: TextSpot,
    clip: Bounds<Pixels>,
    // Of the shown text.
    parts: MarkedParts,
}

#[derive(Clone, Copy)]
pub(crate) struct MarkableSpot {
    spot: TextSpot,
    bounds: Bounds<Pixels>,
    clip: Bounds<Pixels>,
}

#[derive(Default)]
pub(crate) struct MarkState {
    source: Option<Rc<dyn TextMarks>>,
    // Those with marked letters in this frame.
    lettered: Vec<TextSpot>,
    current: Option<MarkedText>,
}

impl Window {
    /// Marks letters from the next frame on, until it's called with nothing.
    pub fn set_text_marks(&mut self, marks: Option<Rc<dyn TextMarks>>) {
        self.text_marks.source = marks;
        self.text_marks.current = None;
        self.text_marks.lettered.clear();
        // Views that are drawn from their cache would keep the old ones.
        self.refresh();
    }

    /// Where the current mark is, if it was drawn in the last frame.
    pub fn marked_text(&self) -> Option<MarkedText> {
        self.text_marks.current
    }

    /// The texts of the last frame that can have marks, as they were laid out. Also those that are
    /// scrolled away.
    pub fn each_markable_text(&self, mut visit: impl FnMut(TextSpot, &SharedString)) {
        for item in &self.rendered_frame.text_items {
            if let TextItem::Markable(text) = item
                && let Some(layout) = text.layout.0.borrow().as_ref()
            {
                visit(text.spot, &layout.source);
            }
        }
    }

    /// The first text in view in the last frame that can have marks and that `is_known`, with its
    /// spot.
    pub fn first_markable_text(
        &self,
        mut is_known: impl FnMut(TextSpot, &SharedString) -> bool,
    ) -> Option<(TextSpot, SharedString)> {
        self.rendered_frame.text_items.iter().find_map(|item| {
            let TextItem::Markable(text) = item else {
                return None;
            };
            let layout = text.layout.0.borrow();
            let layout = layout.as_ref()?;
            let is_seen = !layout.bounds?.intersect(&text.clip).is_empty();
            (is_seen && is_known(text.spot, &layout.source))
                .then(|| (text.spot, layout.source.clone()))
        })
    }

    pub(crate) fn begin_text_spot(&mut self, spot: TextSpot, bounds: Bounds<Pixels>) {
        self.text_scope.spot = Some(spot);
        if self.text_marks.source.is_some() && self.element_opacity != 0. {
            let clip = self.content_mask().bounds;
            let spot = MarkableSpot { spot, bounds, clip };
            self.next_frame.text_items.push(TextItem::Spot(spot));
        }
    }

    // Returns where the text is in the frame's list.
    pub(crate) fn insert_markable_text(&mut self, layout: &TextLayout) -> Option<usize> {
        self.text_marks.source.as_ref()?;
        let spot = self
            .text_scope
            .spot
            .filter(|_| self.element_opacity != 0.)?;
        let clip = self.content_mask().bounds;
        let text = MarkableText {
            layout: layout.clone(),
            spot,
            clip,
            parts: MarkedParts::default(),
        };
        self.next_frame.text_items.push(TextItem::Markable(text));
        Some(self.next_frame.text_items.len() - 1)
    }

    // Between laying out a frame and painting it.
    pub(crate) fn place_text_marks(&mut self) {
        let state = &mut self.text_marks;
        let Some(source) = &state.source else {
            return;
        };
        source.begin();
        state.lettered.clear();
        state.current = None;
        for item in &mut self.next_frame.text_items {
            let TextItem::Markable(text) = item else {
                continue;
            };
            let layout = text.layout.0.borrow();
            let Some(layout) = layout.as_ref() else {
                continue;
            };
            let parts = &mut text.parts;
            parts.clear();
            source.find(text.spot, &layout.source, &mut |part, mark| {
                parts.push((part, mark))
            });
            if parts.is_empty() {
                continue;
            }
            if state.lettered.last() != Some(&text.spot) {
                state.lettered.push(text.spot);
            }
            layout.map_to_shown(parts.iter_mut().map(|(part, _)| part));
            let current = parts.iter().find(|(_, mark)| *mark == TextMark::Current);
            if let Some(current) = current {
                let mut bounds: Option<Bounds<Pixels>> = None;
                layout.each_box_of(std::slice::from_ref(current), |part, _| {
                    bounds = Some(bounds.map_or(part, |bounds| bounds.union(&part)));
                });
                let clip = text.clip;
                state.current = bounds.map(|bounds| MarkedText {
                    bounds,
                    clip,
                    has_letters: true,
                });
            }
        }
        if state.current.is_none() {
            state.current = self
                .next_frame
                .text_items
                .iter()
                .find_map(|item| match item {
                    TextItem::Spot(MarkableSpot { spot, bounds, clip })
                        if source.of_spot(*spot) == Some(TextMark::Current) =>
                    {
                        Some(MarkedText {
                            bounds: *bounds,
                            clip: *clip,
                            has_letters: false,
                        })
                    }
                    _ => None,
                });
        }
    }

    pub(crate) fn take_marked_parts(&mut self, index: usize) -> Option<MarkedParts> {
        match self.next_frame.text_items.get_mut(index)? {
            TextItem::Markable(text) => {
                Some(std::mem::take(&mut text.parts)).filter(|parts| !parts.is_empty())
            }
            _ => None,
        }
    }

    pub(crate) fn paint_marked_parts(&mut self, layout: &TextLayout, parts: &MarkedParts) {
        let Some(source) = self.text_marks.source.clone() else {
            return;
        };
        if let Some(layout) = layout.0.borrow().as_ref() {
            layout.each_box_of(parts, |bounds, mark| {
                let colors = source.colors(mark);
                let quad = fill(bounds, colors.fill).corner_radii(RADIUS);
                self.paint_quad(quad.border_widths(BORDER).border_color(colors.border));
            });
        }
    }

    // Nothing where the letters themselves are marked.
    pub(crate) fn paint_text_spot(&mut self, spot: TextSpot, bounds: Bounds<Pixels>) {
        let state = &self.text_marks;
        let Some(source) = &state.source else {
            return;
        };
        // Letters that are cut off can't show where it is.
        let has_current = state.current.is_some_and(|current| {
            current.has_letters && !current.bounds.intersect(&current.clip).is_empty()
        });
        let mark = match source.of_spot(spot) {
            Some(TextMark::Current) if !has_current => TextMark::Current,
            Some(_) if !state.lettered.contains(&spot) => TextMark::Found,
            _ => return,
        };
        let color = source.colors(mark).border;
        let bounds = Bounds::new(
            bounds.origin - Point::new(SPOT_MARGIN, SPOT_MARGIN),
            bounds.size + size(SPOT_MARGIN * 2., SPOT_MARGIN * 2.),
        );
        let frame = outline(bounds, color, BorderStyle::Solid).corner_radii(SPOT_RADIUS);
        self.paint_quad(frame.border_widths(SPOT_BORDER));
    }
}
