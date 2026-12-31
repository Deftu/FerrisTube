use std::cell::Cell;
use std::time::{Duration, Instant};

use ferristube_ui::motion::{Curve, paced, progress};
use gpui::{App, Move, Pixels, Window, point, px};

use crate::motion::{
    LEAN_EDGE, LEAN_RADIUS, LEAN_SCALE, PAGE, PAGE_SHRINKS, SLIDE, SLIDE_FADES, SLIDE_WAY, TAB, TAB_CURVE, TAB_RISES,
};
use crate::pages::Page;
use crate::tabs::Tab;

// Android's `fast_out_extra_slow_in`, which is made of two curves: until this share of the time and of the way, and from
// then on.
const FAST: (f32, f32, Curve) = (1.0 / 6.0, 0.4, Curve::new(0.3, 0.0, 0.8, 0.15));
const SLOW: Curve = Curve::new(0.05, 0.7, 0.1, 1.0);

// What fills the room above the tabs.
#[derive(Clone)]
pub enum Shown {
    Tab(Tab),
    Page(Page),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    // One page over another, or away again.
    Page,
    // Like an app of its own: in, and out again.
    SlideIn,
    SlideOut,
    Tab,
}

// How far a page gave way to the back gesture, and from which edge that came.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Lean {
    pub share: f32,
    pub is_from_right: bool,
}

// From one page to another.
pub struct Turn {
    pub kind: Kind,
    // What it leaves.
    pub from: Shown,
    lean: Lean,
    // The first frame has all of a new page to lay out, so the time only begins to count with the second one.
    start: Cell<Option<Instant>>,
    is_drawn: Cell<bool>,
}

// Where both pages are. Nothing for one that isn't drawn. Only the one that it goes to takes touches, even while the other
// one lies above it.
pub struct Places {
    pub from: Option<Move>,
    pub to: Move,
    pub is_from_above: bool,
}

impl Shown {
    pub fn slides(&self) -> bool {
        matches!(self, Self::Page(Page::Settings(_) | Page::Computers(_)))
    }
}

impl Turn {
    pub fn new(kind: Kind, from: Shown, lean: Lean) -> Self {
        Self { kind, from, lean, start: Cell::new(None), is_drawn: Cell::new(false) }
    }

    fn lasts(&self) -> Duration {
        paced(match self.kind {
            Kind::Page => PAGE,
            Kind::SlideIn | Kind::SlideOut => SLIDE,
            Kind::Tab => TAB,
        })
    }

    pub fn is_over(&self, cx: &App) -> bool {
        cx.reduce_motion() || self.start.get().is_some_and(|start| start.elapsed() >= self.lasts())
    }

    fn time(&self) -> f32 {
        match self.start.get() {
            Some(start) => return progress(start, self.lasts()),
            None if self.is_drawn.replace(true) => self.start.set(Some(Instant::now())),
            None => {}
        }
        0.0
    }

    pub fn places(&self, width: Pixels, window: &Window) -> Places {
        window.request_motion_frame();
        let places = self.moves(width);
        Places { from: places.from.map(|from| Move { takes_touches: false, ..from }), ..places }
    }

    fn moves(&self, width: Pixels) -> Places {
        let time = self.time();
        let sideways = |way: f32, opacity: f32| Move { shift: point(px(way), px(0.0)), opacity, ..Move::default() };
        match self.kind {
            Kind::Page => {
                let leaned = self.lean.place(width);
                let from = Move { scale: leaned.scale * (1.0 - PAGE_SHRINKS * time), opacity: 1.0 - time, ..leaned };
                Places { from: Some(from), to: Move::default(), is_from_above: true }
            }
            Kind::SlideIn => {
                let way = SLIDE_WAY * slid(time);
                Places {
                    from: Some(sideways(-way, 1.0)),
                    to: sideways(SLIDE_WAY - way, faded(time)),
                    is_from_above: false,
                }
            }
            Kind::SlideOut => {
                let way = SLIDE_WAY * slid(time);
                let leaned = self.lean.place(width);
                let shift = point(leaned.shift.x + px(way), leaned.shift.y);
                let from = Move { shift, opacity: 1.0 - faded(time), ..leaned };
                let to = if self.lean.share > 0.0 { Move::default() } else { sideways(way - SLIDE_WAY, 1.0) };
                Places { from: Some(from), to, is_from_above: true }
            }
            Kind::Tab => {
                let time = TAB_CURVE.at(time);
                let shift = point(px(0.0), px(TAB_RISES * (1.0 - time)));
                Places { from: None, to: Move { shift, opacity: time, ..Move::default() }, is_from_above: false }
            }
        }
    }
}

fn slid(time: f32) -> f32 {
    let (until, way, fast) = FAST;
    if time < until { way * fast.at(time / until) } else { way + (1.0 - way) * SLOW.at((time - until) / (1.0 - until)) }
}

fn faded(time: f32) -> f32 {
    let (wait, lasts) = SLIDE_FADES;
    let now = SLIDE.mul_f32(time).saturating_sub(wait);
    (now.as_secs_f32() / lasts.as_secs_f32()).min(1.0)
}

impl Lean {
    // It gets smaller and moves away from the finger, up to a small space at the other edge.
    pub fn place(self, width: Pixels) -> Move {
        let way = (width * (LEAN_SCALE / 2.0) - px(LEAN_EDGE)).max(px(0.0)) * self.share;
        Move {
            shift: point(if self.is_from_right { -way } else { way }, px(0.0)),
            scale: 1.0 - LEAN_SCALE * self.share,
            radius: px(LEAN_RADIUS * self.share),
            ..Move::default()
        }
    }
}
