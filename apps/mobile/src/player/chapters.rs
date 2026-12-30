use std::rc::Rc;

use ferristube_innertube::Chapter as Found;
use ferristube_ui::theme::{AD_PROGRESS, black};
use gpui::prelude::*;
use gpui::{Bounds, Hsla, SharedString, canvas, fill, point, px, rgb, size};

use super::Player;

const GAP: f32 = 2.0;
const AD_MARK: f32 = 4.0;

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
    width: f32,
    color: Hsla,
}

impl Chapters {
    pub fn new(found: &[Found]) -> Self {
        let chapter = |found: &Found| Chapter { title: found.title.clone().into(), start: found.start };
        Self { list: found.iter().map(chapter).collect(), marks: Rc::default() }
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
        let gaps = gaps.map(|start| Mark { at: share(start), width: GAP, color: black(0.6) });
        let ads = self.breaks.marks();
        let ads = ads.map(|start| Mark { at: share(start), width: AD_MARK, color: rgb(AD_PROGRESS).into() });
        self.chapters.marks = gaps.chain(ads).collect();
    }

    pub(super) fn render_marks(&self) -> Option<impl IntoElement + use<>> {
        let marks = self.chapters.marks.clone();
        (!marks.is_empty()).then(|| {
            canvas(
                |_, _, _| (),
                move |bounds, (), window, _| {
                    for mark in &*marks {
                        let left = bounds.left() + (bounds.size.width - px(mark.width)) * mark.at;
                        let area = Bounds::new(point(left, bounds.top()), size(px(mark.width), bounds.size.height));
                        window.paint_quad(fill(area, mark.color));
                    }
                },
            )
            .absolute()
            .inset_0()
        })
    }
}
