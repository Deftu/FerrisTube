use std::time::{Duration, Instant};

use ferristube_ui::motion::{Curve, FILL, VANISH, paced};
use gpui::{App, Window};

// All measured on YouTube's app for Android at 60 frames a second, unless something else is said.
// One page of the app over another: the old one fades out on top and shrinks a little. Nothing slides.
pub const PAGE: Duration = Duration::from_millis(100);
pub const PAGE_SHRINKS: f32 = 0.025;
// Settings come as Android's own pages do: both move by this much, and the new one fades in on the way.
pub const SLIDE: Duration = Duration::from_millis(450);
pub const SLIDE_WAY: f32 = 96.0;
pub const SLIDE_FADES: (Duration, Duration) = (Duration::from_millis(50), Duration::from_millis(83));
// Another tab comes up from below by this much, and fades in.
pub const TAB: Duration = Duration::from_millis(275);
pub const TAB_RISES: f32 = 42.0;
pub const TAB_CURVE: Curve = FILL;
// A sheet rises fast and comes to rest slowly, and falls faster and faster.
pub const RISE: Duration = Duration::from_millis(200);
pub const RISE_CURVE: Curve = Curve::new(0.05, 0.7, 0.1, 1.0);
pub const FALL: Duration = Duration::from_millis(135);
pub const FALL_CURVE: Curve = VANISH;
// Under the back gesture, as Android's guide for apps has it: how small a page gets, its corners, and the space that it
// keeps to the edge it moves to.
pub const LEAN_SCALE: f32 = 0.1;
pub const LEAN_RADIUS: f32 = 28.0;
pub const LEAN_EDGE: f32 = 8.0;
// How stiff a spring is that brings a sheet or a header to its place.
pub const SHEET: f32 = 20.0;
pub const HEADER: f32 = 24.0;
// To the top of a list.
pub const CLIMB: f32 = 12.0;
// The jump of a thumb that was pressed, and by how much of its size.
pub const JUMP: Duration = Duration::from_millis(350);
pub const JUMP_SWELLS: f32 = 0.35;
// Pictures that had to load.
pub const PICTURE: Duration = Duration::from_millis(180);

// Of a spring's own time, after which nobody sees it move.
const SETTLED: f32 = 9.0;

// A value on its way, which takes over the speed of whatever moved it. It comes to rest without swinging, unless it's
// thrown.
#[derive(Clone, Copy, Debug)]
pub struct Spring {
    from: f32,
    to: f32,
    speed: f32,
    stiffness: f32,
    since: Instant,
    // A way with a time of its own instead.
    course: Option<(Duration, Curve)>,
}

impl Spring {
    pub fn at(value: f32) -> Self {
        Self { from: value, to: value, speed: 0.0, stiffness: SHEET, since: Instant::now(), course: None }
    }

    fn time(&self) -> f32 {
        self.since.elapsed().as_secs_f32()
    }

    pub fn is_running(&self) -> bool {
        if let Some((lasts, _)) = self.course {
            return self.from != self.to && self.since.elapsed() < lasts;
        }
        (self.from != self.to || self.speed != 0.0) && self.time() * self.stiffness < SETTLED
    }

    pub fn value(&self) -> f32 {
        if !self.is_running() {
            return self.to;
        }
        if let Some((lasts, curve)) = self.course {
            let share = self.time() / lasts.as_secs_f32().max(0.001);
            return self.from + (self.to - self.from) * curve.at(share);
        }
        let (time, way) = (self.time(), self.from - self.to);
        self.to + (way + (self.speed + self.stiffness * way) * time) * (-self.stiffness * time).exp()
    }

    // In units per second.
    pub fn speed(&self) -> f32 {
        if !self.is_running() || self.course.is_some() {
            return 0.0;
        }
        let (time, way) = (self.time(), self.from - self.to);
        let pull = self.speed + self.stiffness * way;
        (pull - self.stiffness * (way + pull * time)) * (-self.stiffness * time).exp()
    }

    // How solid something is that comes and goes with this, from 0 to 1. Under a finger, or thrown, nothing shines
    // through it.
    pub fn solid(&self) -> f32 {
        if self.course.is_none() || !self.is_running() {
            return 1.0;
        }
        (self.value() / self.from.max(self.to)).clamp(0.0, 1.0).sqrt()
    }

    pub fn target(&self) -> f32 {
        self.to
    }

    // Goes on from where it is, at its own speed.
    pub fn go(&mut self, to: f32, stiffness: f32, cx: &App) {
        let speed = self.speed();
        self.throw(to, speed, stiffness, cx);
    }

    pub fn throw(&mut self, to: f32, speed: f32, stiffness: f32, cx: &App) {
        *self = if cx.reduce_motion() {
            Self::at(to)
        } else {
            Self { from: self.value(), to, speed, stiffness, since: Instant::now(), course: None }
        };
    }

    // Without a finger that had any speed.
    pub fn glide(&mut self, to: f32, lasts: Duration, curve: Curve, cx: &App) {
        *self = if cx.reduce_motion() {
            Self::at(to)
        } else {
            Self { from: self.value(), course: Some((paced(lasts), curve)), ..Self::at(to) }
        };
    }

    // Draws the view again until it's still.
    pub fn follow(&self, window: &Window) -> f32 {
        if self.is_running() {
            window.request_motion_frame();
        }
        self.value()
    }
}
