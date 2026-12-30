use gpui::{App, Pixels, px};

use crate::motion::{GLIDE_TIME, SLIDE, Transition};

// A height on its way to another one. It only moves in `step`, so everything in one frame agrees on it.
pub struct Glide {
    value: Transition,
    now: Pixels,
    has_target: bool,
}

impl Glide {
    pub fn from(height: Pixels, cx: &App) -> Option<Self> {
        let glide = Self { value: Transition::at(f32::from(height)), now: height, has_target: false };
        (!cx.reduce_motion()).then_some(glide)
    }

    pub fn go(&mut self, to: Pixels) {
        self.value.go(f32::from(to), GLIDE_TIME, SLIDE);
        self.has_target = true;
    }

    pub fn height(&self) -> Pixels {
        self.now
    }

    // Whether it's still on its way.
    pub fn step(&mut self) -> bool {
        let is_running = !self.has_target || self.value.is_running();
        self.now = px(self.value.value());
        is_running
    }
}

pub fn step(glide: &mut Option<Glide>) {
    if glide.as_mut().is_some_and(|glide| !glide.step()) {
        *glide = None;
    }
}
