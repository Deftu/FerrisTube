use std::time::Duration;

use gpui::prelude::*;
use gpui::{Context, Pixels, ScrollEvent, ScrollSource, Task, Window, px};

use super::short::Short;
use super::{ShortsPage, space};
use crate::slide_up::follow;
use crate::strip::SETTLE;
use crate::touch::{Pull, pass_tap};

const HOLD_TIME: Duration = Duration::from_millis(500);
// Guessed: in pixels per second, a faster finger decides by its direction alone.
const THROW: f32 = 350.0;
// Of the page, for a slower one.
const FAR: f32 = 0.4;

// What the finger on the page does.
#[derive(Default)]
pub struct PullState {
    // Where the finger was once it counted as moving, so that nothing jumps then.
    from: Option<Pixels>,
    // It moves sideways, which does nothing.
    is_lost: bool,
    hold: Option<Task<()>>,
}

impl ShortsPage {
    pub(super) fn swipe_area(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let this = cx.weak_entity();
        self.finger.area(move |pull, window, cx| {
            let _ = this.update(cx, |this, cx| this.on_pull(pull, window, cx));
        })
    }

    fn on_pull(&mut self, pull: Pull, window: &Window, cx: &mut Context<Self>) {
        // The Short above a sheet only closes it.
        if self.has_panel() {
            if matches!(pull, Pull::Tap(_) | Pull::End { .. }) {
                self.close_panel(cx);
            }
            return;
        }
        let height = f32::from(space(window).height);
        match pull {
            Pull::Down => {
                self.pull = PullState::default();
                if self.strip.is_moving() {
                    self.settle = None;
                    self.strip.hold();
                } else {
                    self.start_hold(cx);
                }
            }
            Pull::Start(_) => {
                self.pull.hold = None;
                if !self.is_fast(cx) && !self.strip.is_held() {
                    self.strip.hold();
                }
            }
            Pull::Move(_) if self.is_fast(cx) || self.pull.is_lost => return,
            Pull::Move(way) => {
                let from = *self.pull.from.get_or_insert_with(|| {
                    self.pull.is_lost = way.x.abs() > way.y.abs();
                    way.y
                });
                if self.pull.is_lost {
                    return;
                }
                let moved = f32::from(way.y - from) / height;
                let (first, last) = self.ends();
                self.strip.drag(moved, first, last);
                self.follow_finger(cx);
            }
            Pull::Tap(_) | Pull::Lost | Pull::End { .. } if self.end_hold(cx) => self.snap(0, 0.0, cx),
            Pull::Tap(at) => {
                if self.strip.is_held() {
                    self.snap(0, 0.0, cx);
                } else {
                    pass_tap(at, window, cx);
                }
            }
            Pull::Lost => self.snap(0, 0.0, cx),
            Pull::End { speed, .. } => {
                let speed = if self.pull.is_lost { 0.0 } else { speed.y };
                let away = self.strip.value() - self.middle();
                let direction = match speed {
                    speed if speed < -THROW => i32::from(away > -0.5),
                    speed if speed > THROW => -i32::from(away < 0.5),
                    _ if away > FAR => 1,
                    _ if away < -FAR => -1,
                    _ => 0,
                };
                self.snap(direction, -speed / height, cx);
            }
        }
        follow(pull.is_moving(), window, cx);
    }

    // On a keyboard. Returns whether it means something here.
    pub fn press_key(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        match key {
            "space" => {
                if let Some(short) = self.current().cloned() {
                    short.update(cx, Short::toggle);
                }
            }
            "up" | "down" if !self.has_panel() => self.step(if key == "down" { 1 } else { -1 }, 0.0, cx),
            _ => return false,
        }
        cx.notify();
        true
    }

    // One Short for each turn of the wheel, however far a trackpad says that it went.
    pub(super) fn on_wheel(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) {
        let way = event.delta.pixel_delta(px(20.0)).y;
        if event.source != ScrollSource::Pointer || way == px(0.0) || self.has_panel() || self.strip.is_moving() {
            return;
        }
        self.step(if way < px(0.0) { 1 } else { -1 }, 0.0, cx);
        cx.notify();
    }

    #[expect(clippy::cast_precision_loss, reason = "nobody goes through that many")]
    fn middle(&self) -> f32 {
        self.place as f32
    }

    // How far the strip goes, in its own places.
    fn ends(&self) -> (f32, f32) {
        let order = self.order.as_ref();
        let has_before = order.is_some_and(|order| order.short_before(self.at).is_some());
        let has_after = order.is_some_and(|order| order.short_after(self.at).is_some());
        let middle = self.middle();
        (middle - f32::from(u8::from(has_before)), middle + f32::from(u8::from(has_after)))
    }

    // The one that comes in from above opens as soon as the finger goes there.
    fn follow_finger(&mut self, cx: &mut Context<Self>) {
        let Some(order) = &self.order else { return };
        let before = order.short_before(self.at).filter(|_| self.strip.value() < self.middle());
        if self.other != before {
            self.other = before;
            self.arrange(cx);
        }
    }

    // Lets go of the strip. `speed` is in pages per second, upwards.
    fn snap(&mut self, direction: i32, speed: f32, cx: &mut Context<Self>) {
        if direction != 0 {
            return self.step(direction, speed, cx);
        }
        let target = self.middle();
        if self.strip.value() != target || self.strip.is_held() {
            self.glide_to(target, speed, cx);
        }
    }

    pub(super) fn step(&mut self, direction: i32, speed: f32, cx: &mut Context<Self>) {
        let Some(order) = &self.order else { return };
        let target = if direction > 0 { order.short_after(self.at) } else { order.short_before(self.at) };
        let has_more = direction > 0 && order.next().is_some();
        self.waits_for_more = false;
        let Some(target) = target else {
            self.waits_for_more = has_more;
            self.ask_for_more(cx);
            return self.glide_to(self.middle(), speed, cx);
        };
        if let Some(short) = self.current().cloned() {
            short.update(cx, Short::leave);
        }
        // The last picture of the one that goes away stays until it's out of sight.
        self.other = Some(self.at);
        self.at = target;
        self.place += direction;
        self.enter(cx);
        self.glide_to(self.middle(), speed, cx);
    }

    fn glide_to(&mut self, target: f32, speed: f32, cx: &mut Context<Self>) {
        if cx.reduce_motion() || !self.is_shown || !self.is_visible {
            self.strip.put(target);
            return self.arrive(cx);
        }
        self.strip.let_go(target, speed);
        self.settle = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SETTLE).await;
            let _ = this.update(cx, Self::arrive);
        }));
        cx.notify();
    }

    pub(super) fn arrive(&mut self, cx: &mut Context<Self>) {
        self.settle = None;
        self.strip.put(self.middle());
        self.other = None;
        self.arrange(cx);
        let next = self.slots.iter().find(|slot| slot.index > self.at);
        if let Some(next) = next {
            next.view.update(cx, Short::rewind);
        }
    }

    fn is_fast(&self, cx: &Context<Self>) -> bool {
        self.current().is_some_and(|short| short.read(cx).is_fast())
    }

    fn start_hold(&mut self, cx: &Context<Self>) {
        self.pull.hold = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(HOLD_TIME).await;
            let _ = this.update(cx, |this, cx| {
                if let Some(short) = this.current().cloned() {
                    short.update(cx, Short::go_fast);
                }
            });
        }));
    }

    // Returns true if the Short went faster, and the finger is used up.
    fn end_hold(&mut self, cx: &mut Context<Self>) -> bool {
        self.pull.hold = None;
        self.current().cloned().is_some_and(|short| short.update(cx, Short::end_fast))
    }
}
