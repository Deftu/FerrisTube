use std::cell::Cell;
use std::f32::consts::PI;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use gpui::prelude::*;
use gpui::{Animation, AnimationExt, AnyElement, App, ElementId, Svg, Transformation, Window, size};

// The website's `cubic-bezier` curves, by what they are used for.
pub const SLIDE: Curve = Curve(0.05, 0.0, 0.0, 1.0);
pub const APPEAR: Curve = Curve(0.0, 0.0, 0.2, 1.0);
pub const VANISH: Curve = Curve(0.4, 0.0, 1.0, 1.0);
pub const JUMP: Curve = Curve(0.2, 0.0, 0.6, 1.0);
// Not the website's, for something that fills the whole display.
pub const FILL: Curve = Curve(0.2, 0.0, 0.0, 1.0);

// How long something takes, by what it does. What opens and closes has its times from `Presence`.
// To another place on the page, or to another height.
pub const GLIDE_TIME: Duration = Duration::from_millis(200);
// Controls over a video, which leave faster than they come.
pub const SHOW_CONTROLS: Duration = Duration::from_millis(250);
pub const HIDE_CONTROLS: Duration = Duration::from_millis(100);

// What people chose, as the bits of an `f32`.
static SPEED: AtomicU32 = AtomicU32::new(1_f32.to_bits());

pub fn set_speed(speed: f32) {
    SPEED.store(speed.to_bits(), Ordering::Relaxed);
}

// How long an animation takes that usually takes this long. GPUI's own animations follow the speed by themselves.
pub fn paced(duration: Duration) -> Duration {
    duration.div_f32(f32::from_bits(SPEED.load(Ordering::Relaxed)))
}

#[derive(Clone, Copy, Debug)]
pub struct Curve(f32, f32, f32, f32);

impl Curve {
    pub const fn new(x1: f32, y1: f32, x2: f32, y2: f32) -> Self {
        Self(x1, y1, x2, y2)
    }

    pub fn at(self, time: f32) -> f32 {
        let Self(x1, y1, x2, y2) = self;
        let bezier = |a: f32, b: f32, t: f32| {
            let left = 1.0 - t;
            3.0 * left * left * t * a + 3.0 * left * t * t * b + t * t * t
        };
        let (mut low, mut high) = (0.0, 1.0);
        for _ in 0..16 {
            let middle = (low + high) / 2.0;
            if bezier(x1, x2, middle) < time { low = middle } else { high = middle }
        }
        if time >= 1.0 { 1.0 } else { bezier(y1, y2, low) }
    }
}

pub fn progress(since: Instant, duration: Duration) -> f32 {
    (since.elapsed().as_secs_f32() / duration.as_secs_f32()).min(1.0)
}

// A value that glides to where it has to be. It can turn around on the way.
#[derive(Clone, Copy)]
pub struct Transition {
    from: f32,
    to: f32,
    since: Instant,
    duration: Duration,
    curve: Curve,
}

impl Transition {
    pub fn at(value: f32) -> Self {
        Self { from: value, to: value, since: Instant::now(), duration: Duration::from_millis(1), curve: SLIDE }
    }

    pub fn go(&mut self, to: f32, duration: Duration, curve: Curve) {
        self.go_in(to, paced(duration), curve);
    }

    // Whatever speed was chosen for all the others.
    pub fn go_in(&mut self, to: f32, duration: Duration, curve: Curve) {
        if self.to != to {
            *self = Self { from: self.value(), to, since: Instant::now(), duration, curve };
        }
    }

    pub fn value(&self) -> f32 {
        self.from + (self.to - self.from) * self.curve.at(progress(self.since, self.duration))
    }

    // How much of its time is over, from 0 to 1.
    pub fn time(&self) -> f32 {
        progress(self.since, self.duration)
    }

    pub fn target(&self) -> f32 {
        self.to
    }

    pub fn is_running(&self) -> bool {
        self.from != self.to && self.since.elapsed() < self.duration
    }
}

const OPEN: Duration = Duration::from_millis(150);
const CLOSE: Duration = Duration::from_millis(100);
const OPEN_PANEL: Duration = Duration::from_millis(250);
const CLOSE_PANEL: Duration = Duration::from_millis(200);

// Whether something is shown, for what has to stay on screen while it fades out.
#[derive(Clone, Copy)]
pub struct Presence {
    value: Transition,
    is_shown: bool,
    open: Duration,
    close: Duration,
}

// How far something has come in one frame.
#[derive(Clone, Copy)]
pub struct Look {
    pub value: f32,
    pub is_leaving: bool,
    pub is_running: bool,
}

impl Presence {
    pub fn hidden() -> Self {
        Self { value: Transition::at(0.0), is_shown: false, open: OPEN, close: CLOSE }
    }

    // For what slides in from an edge.
    pub fn panel() -> Self {
        Self::hidden().lasting(OPEN_PANEL, CLOSE_PANEL)
    }

    // For something larger than a menu.
    pub fn lasting(self, open: Duration, close: Duration) -> Self {
        Self { open, close, ..self }
    }

    pub fn opening() -> Self {
        let mut this = Self::hidden();
        this.set(true);
        this
    }

    pub fn set(&mut self, is_shown: bool) {
        self.is_shown = is_shown;
        let (to, duration, curve) = if is_shown { (1.0, self.open, APPEAR) } else { (0.0, self.close, VANISH) };
        self.value.go(to, duration, curve);
    }

    pub fn is_shown(&self) -> bool {
        self.is_shown
    }

    // Whether it's still on screen.
    pub fn is_there(&self) -> bool {
        self.is_shown || self.value.is_running()
    }

    // Nothing once it's gone.
    pub fn look(&self, cx: &App) -> Option<Look> {
        let is_running = self.value.is_running() && !cx.reduce_motion();
        let value = if is_running { self.value.value() } else { 1.0 };
        (self.is_shown || is_running).then_some(Look { value, is_leaving: !self.is_shown, is_running })
    }
}

impl Look {
    // Draws the view again until it's still.
    pub fn follow(self, window: &Window) {
        if self.is_running {
            window.request_animation_frame();
        }
    }
}

// Of the first frame's time, which can be long: it has all of a new page to lay out.
const FIRST_FRAME: Duration = Duration::from_millis(16);

// Something new that comes in by itself, and is in place from then on.
#[derive(Clone, Default)]
pub struct Entrance {
    start: Cell<Start>,
    curve: Option<Curve>,
}

#[derive(Clone, Copy, Default)]
enum Start {
    #[default]
    Over,
    Wanted,
    Drawn(Instant),
    Running(Instant),
}

impl Entrance {
    pub fn now() -> Self {
        Self { start: Cell::new(Start::Wanted), curve: None }
    }

    pub fn along(curve: Curve) -> Self {
        Self { curve: Some(curve), ..Self::now() }
    }

    // How far it has come, from 0 to 1. Belongs in every render, and draws the view again until it's there.
    pub fn follow(&self, window: &Window, cx: &App) -> f32 {
        let start = self.start.get();
        if matches!(start, Start::Over) {
            return 1.0;
        }
        let now = Instant::now();
        let since = match start {
            Start::Wanted | Start::Over => {
                self.start.set(Start::Drawn(now));
                now
            }
            Start::Drawn(since) => {
                let since = since.max(now.checked_sub(FIRST_FRAME).unwrap_or(now));
                self.start.set(Start::Running(since));
                since
            }
            Start::Running(since) => since,
        };
        let time = progress(since, paced(OPEN));
        if time >= 1.0 || cx.reduce_motion() {
            self.start.set(Start::Over);
            return 1.0;
        }
        window.request_animation_frame();
        self.curve.unwrap_or(APPEAR).at(time)
    }
}

// For what is built anew whenever it opens.
pub fn fade_in(part: impl Styled + IntoElement + 'static, id: impl Into<ElementId>) -> AnyElement {
    let fade = Animation::new(OPEN).with_easing(|time| APPEAR.at(time));
    part.with_animation(id, fade, |part, progress| part.opacity(progress)).into_any_element()
}

const POP: Duration = Duration::from_millis(250);

// The short jump of a thumb that was just pressed.
#[derive(Default)]
pub struct Pop(Option<Instant>);

impl Pop {
    pub fn start(&mut self) {
        self.0 = Some(Instant::now());
    }

    pub fn view(&self, icon: Svg, id: impl Into<ElementId>) -> AnyElement {
        // An animation starts over whenever its element comes back, so an old one isn't put on at all.
        if self.0.is_none_or(|since| since.elapsed() >= paced(POP)) {
            return icon.into_any_element();
        }
        let grow = |icon: Svg, time: f32| {
            let scale = 1.0 + 0.25 * (time * PI).sin();
            icon.with_transformation(Transformation::scale(size(scale, scale)))
        };
        icon.with_animation(id, Animation::new(POP).with_easing(|time| JUMP.at(time)), grow).into_any_element()
    }
}
