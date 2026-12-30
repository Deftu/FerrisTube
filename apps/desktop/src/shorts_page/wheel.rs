use std::time::{Duration, Instant};

use gpui::ScrollDelta;

// A swipe on a touchpad keeps sending while it coasts, so it's over only after a pause.
const PAUSE: Duration = Duration::from_millis(180);
const LINE: f32 = 20.0;
// How far a swipe goes before it counts.
const SWIPE: f32 = 30.0;
// Another push while the last one still coasts is a new swipe, once the first has slowed down this much.
const COASTING: f32 = 0.25;
const PUSH: f32 = 3.0;
const LEAST_PUSH: f32 = 8.0;
const LEAST_REST: Duration = Duration::from_millis(400);

// Turns the wheel's movement into single steps: one for each notch of a mouse, one for each swipe.
#[derive(Default)]
pub struct Wheel {
    last: Option<Instant>,
    // Windows sends touchpads as wheels too, but only a mouse always moves by whole lines.
    has_notches: bool,
    moved: f32,
    stepped: Option<Step>,
}

struct Step {
    at: Instant,
    fastest: f32,
    slowest: f32,
}

impl Wheel {
    // 1 for the next Short, -1 for the one before.
    pub fn turn(&mut self, delta: ScrollDelta) -> i32 {
        let (distance, is_notch) = match delta {
            ScrollDelta::Lines(lines) => (-lines.y * LINE, lines.y.fract() == 0.0),
            ScrollDelta::Pixels(pixels) => (-f32::from(pixels.y), false),
        };
        if distance == 0.0 {
            return 0;
        }
        let now = Instant::now();
        let is_new = self.last.is_none_or(|last| now - last >= PAUSE);
        self.last = Some(now);
        if is_new {
            *self = Self { last: self.last, has_notches: is_notch, ..Self::default() };
        }
        let direction = if distance > 0.0 { 1 } else { -1 };
        let speed = distance.abs();
        if self.has_notches {
            self.stepped = Some(Step { at: now, fastest: speed, slowest: speed });
            if is_notch {
                self.moved = distance;
                return direction;
            }
            self.has_notches = false;
            return 0;
        }
        if self.moved * distance < 0.0 || self.stepped.as_mut().is_some_and(|step| step.is_pushed(speed, now)) {
            self.moved = 0.0;
            self.stepped = None;
        }
        self.moved += distance;
        if self.stepped.is_some() || self.moved.abs() < SWIPE {
            return 0;
        }
        self.stepped = Some(Step { at: now, fastest: speed, slowest: speed });
        direction
    }
}

impl Step {
    fn is_pushed(&mut self, speed: f32, now: Instant) -> bool {
        let is_pushed = now - self.at >= LEAST_REST
            && self.slowest <= self.fastest * COASTING
            && speed >= (self.slowest * PUSH).max(LEAST_PUSH);
        self.fastest = self.fastest.max(speed);
        self.slowest = self.slowest.min(speed);
        is_pushed
    }
}
