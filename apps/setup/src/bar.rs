use std::time::{Duration, Instant};

use ferristube_look::theme::{BRAND, BRAND_END, Theme};
use ferristube_setup_sys::Chapter;
use gpui::prelude::*;
use gpui::{Div, Pixels, div, linear_color_stop, linear_gradient, px, relative, rgb};

const HEIGHT: f32 = 5.0;
const GAP: f32 = 3.0;
// Where the chapters begin and how long they are, in shares of the bar.
const CHAPTERS: [(f32, f32); 3] = [(0.0, 0.7), (0.7, 0.2), (0.9, 0.1)];

// How fast the bar follows the work. Reports come in lumps, and this makes one movement out of them.
const FOLLOW: f32 = 8.0;
// Slower, so that people see that it goes back.
const GO_BACK: f32 = 3.5;
const CLOSE_ENOUGH: f32 = 0.002;
// A frame that took longer, for example while the window was hidden, isn't made up for at once.
const LONGEST_FRAME: f32 = 0.05;

// Nobody knows how long the app takes to start. The bar comes this far by itself, and ever slower.
const CREEP_TO: f32 = 0.9;
const CREEP_TIME: f32 = 4.0;

// The seek bar. It follows the real progress evenly.
pub struct Bar {
    shown: f32,
    speed: f32,
    target: f32,
    pull: f32,
    // While something is removed, it runs from full to empty.
    empties: bool,
    creeps_since: Option<Instant>,
    last: Option<Instant>,
}

impl Bar {
    pub fn at(share: f32) -> Self {
        Self { shown: share, speed: 0.0, target: share, pull: FOLLOW, empties: false, creeps_since: None, last: None }
    }

    // From wherever it is now.
    pub fn begin(&mut self, empties: bool) {
        self.empties = empties;
        self.creeps_since = None;
        self.pull = FOLLOW;
        self.target = if empties { 1.0 } else { 0.0 };
    }

    pub fn report(&mut self, chapter: Chapter, done: f32) {
        let (start, length) = CHAPTERS[chapter as usize];
        if chapter == Chapter::Starting {
            self.creeps_since.get_or_insert_with(Instant::now);
        }
        let done = if done.is_nan() { 0.0 } else { done.clamp(0.0, 1.0) };
        self.advance(start + length * done);
    }

    fn advance(&mut self, share: f32) {
        self.target = if self.empties { self.target.min(1.0 - share) } else { self.target.max(share) };
    }

    pub fn finish(&mut self) {
        self.creeps_since = None;
        self.advance(1.0);
    }

    // Without work that it could follow.
    pub fn go_to(&mut self, share: f32) {
        *self = Self { shown: self.shown, speed: self.speed, last: self.last, pull: GO_BACK, ..Self::at(share) };
    }

    pub fn is_there(&self) -> bool {
        self.creeps_since.is_none() && self.shown == self.target
    }

    // Goes on to where it has to be by now.
    pub fn step(&mut self, is_still: bool) {
        if let Some(since) = self.creeps_since {
            let (start, length) = CHAPTERS[Chapter::Starting as usize];
            self.advance(start + length * CREEP_TO * (1.0 - (-since.elapsed().as_secs_f32() / CREEP_TIME).exp()));
        }
        let now = Instant::now();
        let time = self.last.replace(now).map_or(Duration::ZERO, |last| now - last).as_secs_f32().min(LONGEST_FRAME);
        // A critically damped spring, which never goes past its end.
        let away = self.shown - self.target;
        let (push, fade) = (self.speed + self.pull * away, (-self.pull * time).exp());
        self.shown = (self.target + (away + push * time) * fade).clamp(0.0, 1.0);
        self.speed = (self.speed - self.pull * push * time) * fade;
        if is_still || (self.shown - self.target).abs() < CLOSE_ENOUGH {
            (self.shown, self.speed) = (self.target, 0.0);
        }
    }

    // Nothing moves until the next report.
    pub fn rest(&mut self) {
        self.last = None;
    }

    // How much of the work is done, as the bar shows it.
    pub fn percent(&self) -> u32 {
        let done = if self.empties { 1.0 - self.shown } else { self.shown };
        // Numbers like 0.38 are a little less than they say.
        (done * 100.0 + 0.001) as u32
    }

    pub fn view(&self, scale: f32, theme: &Theme, has_contrast: bool) -> Div {
        let parts =
            CHAPTERS.iter().enumerate().map(|(index, &(start, length))| {
                let filled = ((self.shown - start) / length).clamp(0.0, 1.0);
                let is_last = index + 1 == CHAPTERS.len();
                let fill = div().h_full().w(relative(filled)).map(|fill| match (has_contrast, is_last) {
                    (true, _) => fill.bg(theme.inverse),
                    (false, false) => fill.bg(rgb(BRAND)),
                    (false, true) => fill.bg(linear_gradient(
                        90.0,
                        linear_color_stop(rgb(BRAND), 0.0),
                        linear_color_stop(rgb(BRAND_END), 1.0),
                    )),
                });
                div()
                    .h_full()
                    .flex_basis(px(0.0))
                    .flex_grow(length)
                    .overflow_hidden()
                    .rounded(px(1.0))
                    .map(|part| {
                        if has_contrast { part.border_1().border_color(theme.text) } else { part.bg(theme.chip_hover) }
                    })
                    .child(fill)
            });
        div().w_full().h(height(scale)).flex_none().flex().gap(px(GAP)).children(parts)
    }
}

// It's easier to see along with larger text, but it isn't text.
fn height(scale: f32) -> Pixels {
    px((HEIGHT * scale.sqrt()).round())
}
