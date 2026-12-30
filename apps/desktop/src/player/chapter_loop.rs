use std::ops::Range;

use gpui::prelude::*;
use gpui::{Context, Div, div, px, relative, rgb};

use super::section_loop::SectionLoop;
use super::view::PlayerView;
use crate::theme::{BRAND, white};

// The chapter ends this much sooner, so that none of the next one plays.
const EARLY: f64 = 1.0;
const SHORTEST: f64 = 0.5;
// How far beside the chapter the video can go before it no longer repeats.
const SLACK: f64 = 1.0;
// How much taller its part of the progress bar is.
const TALLER: f32 = 1.8;

impl PlayerView {
    // The start of the chapter that repeats.
    pub fn repeated_chapter(&self) -> Option<f64> {
        self.chapter_loop.as_ref().map(|chapter| chapter.start)
    }

    pub fn toggle_chapter_repeat(&mut self, start: f64, cx: &mut Context<Self>) {
        if self.repeated_chapter() == Some(start) {
            self.chapter_loop = None;
            cx.notify();
            return;
        }
        let chapters = &self.facts.chapters;
        let Some(index) = chapters.iter().position(|chapter| chapter.start == start) else { return };
        let end = chapters.get(index + 1).map_or(self.duration(), |next| next.start);
        if end <= start || self.is_or_was_live() {
            return;
        }
        let is_playing_it = self.status().is_some_and(|status| (start..end - EARLY).contains(&status.position));
        self.section = SectionLoop::default();
        self.chapter_loop = Some(start..end);
        if !is_playing_it {
            self.seek(start, cx);
        }
        cx.notify();
    }

    // Where to go on from, once the chapter is over.
    pub(super) fn chapter_start_after(&self, position: f64) -> Option<f64> {
        let chapter = self.chapter_loop.as_ref()?;
        (position >= last(chapter)).then_some(chapter.start)
    }

    // Going somewhere else ends it.
    pub(super) fn leave_chapter(&mut self, position: f64) {
        self.chapter_loop.take_if(|chapter| !(chapter.start - SLACK..=last(chapter)).contains(&position));
    }

    pub(super) fn render_repeated_part(&self, duration: f64, played: f32) -> Option<Div> {
        let Range { start, end } = self.section.range().or(self.chapter_loop.as_ref())?.clone();
        let share = |time: f64| (time / duration).clamp(0.0, 1.0) as f32;
        let (left, width) = (share(start), share(end) - share(start));
        let done = if width > 0.0 { ((played - left) / width).clamp(0.0, 1.0) } else { 0.0 };
        Some(
            div()
                .absolute()
                .left(relative(left))
                .w(relative(width))
                .top(relative((1.0 - TALLER) / 2.0))
                .h(relative(TALLER))
                .overflow_hidden()
                .rounded(px(1.0))
                .bg(white(0.5))
                .child(div().h_full().w(relative(done)).bg(rgb(BRAND))),
        )
    }
}

fn last(chapter: &Range<f64>) -> f64 {
    (chapter.end - EARLY).max(chapter.start + SHORTEST)
}
