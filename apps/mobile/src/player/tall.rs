use std::time::Duration;

use ferristube_ui::motion::{Curve, Transition};
use gpui::{Pixels, px};

// What an upright or square video has over the usual height.
pub struct Tall {
    // At most.
    extra: Pixels,
    // As much of that as the page below hasn't scrolled over.
    pub room: Pixels,
    // Where it began to change.
    from: Pixels,
    pub grown: Transition,
    // How much of the page a panel covers. It wants all of its height.
    covered: f32,
}

impl Default for Tall {
    fn default() -> Self {
        Self { extra: px(0.0), room: px(0.0), from: px(0.0), grown: Transition::at(1.0), covered: 0.0 }
    }
}

impl Tall {
    pub fn extra(&self) -> Pixels {
        self.extra
    }

    // The page has to make as much room before the next frame, and `follow` has to be called then.
    pub fn go(&mut self, extra: Pixels, time: Duration, curve: Curve) {
        self.from = self.free();
        self.extra = extra;
        self.grown = Transition::at(if time.is_zero() { 1.0 } else { 0.0 });
        self.grown.go(1.0, time, curve);
    }

    pub fn follow(&mut self, room: Pixels, covered: f32) {
        self.room = room;
        self.covered = covered;
    }

    // Without a panel.
    pub fn free(&self) -> Pixels {
        self.from + (self.room - self.from) * self.grown.value()
    }

    pub fn shown(&self) -> Pixels {
        self.free() * (1.0 - self.covered)
    }

    // Neither as tall as it can be nor as low.
    pub fn is_between(&self) -> bool {
        let shown = self.shown();
        shown > px(0.0) && shown < self.extra
    }
}
