use std::ops::Range;
use std::rc::Rc;

use ferristube_innertube::Chapter as Found;
use ferristube_ui::theme::{AD_PROGRESS, black, white};
use gpui::prelude::*;
use gpui::{Bounds, Hsla, SharedString, canvas, fill, point, px, rgb, size};

use super::Player;

const GAP: f32 = 2.0;
const AD_MARK: f32 = 4.0;
const LEAST: f32 = 2.0;

#[derive(Default)]
pub struct Chapters {
    list: Vec<Chapter>,
    // The gaps between them and where ads will play, as shares of the bar.
    marks: Rc<[Mark]>,
}

struct Chapter {
    title: SharedString,
    start: f64,
}

#[derive(Clone, Copy)]
struct Mark {
    at: f32,
    // For a span. Its width below is the least it has.
    until: Option<f32>,
    width: f32,
    color: Hsla,
}

impl Chapters {
    pub fn new(found: &[Found]) -> Self {
        let chapter = |found: &Found| Chapter { title: found.title.clone().into(), start: found.start };
        Self { list: found.iter().map(chapter).collect(), marks: Rc::default() }
    }

    pub fn range_at(&self, position: f64, duration: f64) -> Option<Range<f64>> {
        let index = self.list.iter().rposition(|chapter| chapter.start <= position)?;
        let start = self.list[index].start;
        let end = self.list.get(index + 1).map_or(duration, |next| next.start);
        (end > start).then_some(start..end)
    }

    pub fn title_at(&self, position: f64) -> Option<SharedString> {
        Some(self.list.iter().rev().find(|chapter| chapter.start <= position)?.title.clone())
    }
}

impl Player {
    // For when the chapters, the breaks or the length have changed.
    pub(super) fn mark_bar(&mut self) {
        let duration = self.duration();
        if duration <= 0.0 || self.is_live() {
            self.chapters.marks = Rc::default();
            return;
        }
        #[expect(clippy::cast_possible_truncation, reason = "a share needs no more")]
        let share = |time: f64| (time / duration).clamp(0.0, 1.0) as f32;
        let starts = self.chapters.list.iter().map(|chapter| chapter.start);
        let gaps = starts.filter(|start| *start > 0.0 && *start < duration);
        let gaps = gaps.map(|start| Mark { at: share(start), until: None, width: GAP, color: black(0.6) });
        let ads = self.breaks.marks();
        let ads =
            ads.map(|start| Mark { at: share(start), until: None, width: AD_MARK, color: rgb(AD_PROGRESS).into() });
        let segments = self.segments.known.marks().iter().map(|mark| {
            let (start, end) = (share(mark.segment.range.start), share(mark.segment.range.end));
            let color = Hsla::from(rgb(mark.segment.colour)).opacity(0.7);
            Mark { at: start, until: Some(end), width: LEAST, color }
        });
        let part = self.repeat.range().map(|range| {
            let (start, end) = (share(range.start), share(range.end));
            Mark { at: start, until: Some(end), width: LEAST, color: white(0.6) }
        });
        // In this order, so that the gaps and the ads stay visible.
        self.chapters.marks = segments.chain(part).chain(gaps).chain(ads).collect();
    }

    pub(super) fn render_marks(&self) -> Option<impl IntoElement + use<>> {
        let marks = self.chapters.marks.clone();
        (!marks.is_empty()).then(|| {
            canvas(
                |_, _, _| (),
                move |bounds, (), window, _| {
                    for mark in &*marks {
                        let whole = bounds.size.width;
                        let (left, width) = match mark.until {
                            Some(until) => (whole * mark.at, (whole * (until - mark.at)).max(px(mark.width))),
                            None => ((whole - px(mark.width)) * mark.at, px(mark.width)),
                        };
                        let left = bounds.left() + left;
                        let area = Bounds::new(point(left, bounds.top()), size(width, bounds.size.height));
                        window.paint_quad(fill(area, mark.color));
                    }
                },
            )
            .absolute()
            .inset_0()
        })
    }
}
