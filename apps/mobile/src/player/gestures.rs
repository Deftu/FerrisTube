use std::mem::take;
use std::time::Duration;

use ferristube_phone_sys::{Haptic, haptic};
use ferristube_text as text;
use ferristube_ui::motion::{APPEAR, Transition};
use gpui::prelude::*;
use gpui::{Context, Div, Pixels, Point, Stateful, Window, px};

use super::controls::{GRIP, PLAY};
use super::up_next::UpNext;
use super::{Player, PlayerEvent, Stage};
use crate::readers::Spoken;
use crate::touch::{Pinch, Pull, SLOP};

// How long the small player waits for a second tap.
const SECOND_TAP: Duration = Duration::from_millis(250);
// On both sides of where the video was, for a finger that seeks. Guessed.
const TAKES_BACK: f64 = 8.0;
// How far a screen reader moves the video at once, in seconds.
const SPOKEN_STEP: f64 = 10.0;

// What the finger went before anybody knew what it wanted would else be a jump.
fn past_slop(way: Pixels) -> Pixels {
    way - way.clamp(-SLOP, SLOP)
}

impl Player {
    // On the video across the page.
    pub(super) fn page_area(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let this = cx.weak_entity();
        self.page.area(move |pull, window, cx| {
            let _ = this.update(cx, |this, cx| this.on_page_pull(pull, window, cx));
        })
    }

    fn on_page_pull(&mut self, pull: Pull, window: &Window, cx: &mut Context<Self>) {
        if self.is_precise() {
            if let Pull::Tap(_) = pull {
                self.take_precise(false, cx);
            }
            return;
        }
        let screen = self.space(window);
        match pull {
            Pull::Down => {
                self.zoom.from = self.zoom.away;
                self.pressed = None;
                self.catch_view();
                return self.start_hold(cx);
            }
            // Until it's lifted, a finger that made the video faster does nothing else.
            Pull::Start(_) | Pull::Move(_) if self.is_fast() => return,
            Pull::Start(_) => {
                self.end_hold(cx);
                self.start_look();
                self.controls_until = None;
            }
            Pull::Move(way) if self.looks(way) => return self.look(way, window),
            Pull::Move(way) if self.zoom.is_on() => self.move_zoomed(way, window),
            Pull::Move(way) if self.is_full() => self.place.stretch(past_slop(way.y), screen),
            Pull::Move(way) => {
                let way = past_slop(way.y);
                self.place.pull(way, screen);
                self.place.stretch(-way, screen);
            }
            Pull::End { .. } | Pull::Tap(_) | Pull::Lost if self.end_hold(cx) => {}
            Pull::Lost => {}
            Pull::End { speed, .. } if self.around.is_looking() => self.let_go_of_view(speed, window, cx),
            Pull::End { .. } if self.zoom.is_on() => {}
            Pull::End { speed, .. } if self.is_full() => {
                if self.place.let_go_of_stretch(speed.y, cx) {
                    self.set_full(false, cx);
                }
            }
            Pull::End { way, speed } if way.y < px(0.0) => {
                self.place.show(true, cx);
                if self.place.let_go_of_stretch(-speed.y, cx) {
                    self.set_full(true, cx);
                }
            }
            Pull::End { way, speed } => {
                self.place.stretch(px(0.0), screen);
                self.place.let_go(past_slop(way.y), speed.y, screen, cx);
                cx.emit(PlayerEvent::Moved);
            }
            // The button in the middle lies where most people pull from, so it doesn't take the finger for itself.
            Pull::Tap(at) if self.are_controls_up() && self.is_on_play(at, window) => self.toggle(cx),
            Pull::Tap(at) if self.tap_over(at, window, cx) => {}
            Pull::Tap(at) if self.tap_side(at, window, cx) => {}
            Pull::Tap(_) if self.are_controls_up() => self.controls_until = None,
            Pull::Tap(_) => self.show_controls(cx),
        }
        cx.notify();
    }

    fn is_on_play(&self, at: Point<Pixels>, window: &Window) -> bool {
        let is_shown = matches!(self.stage, Stage::Video) && !self.is_slow();
        let way = at - self.place.whole(self.space(window)).center();
        is_shown && way.magnitude() <= f64::from(PLAY / 2.0)
    }

    pub(super) fn small_area(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let this = cx.weak_entity();
        self.small.area(move |pull, window, cx| {
            let _ = this.update(cx, |this, cx| this.on_small_pull(pull, window, cx));
        })
    }

    fn on_small_pull(&mut self, pull: Pull, window: &Window, cx: &mut Context<Self>) {
        match pull {
            Pull::Down | Pull::Lost => return,
            Pull::Start(_) => self.press = None,
            Pull::Move(_) if self.place.is_aside() => {}
            Pull::Move(way) => self.place.carry(way),
            Pull::End { .. } | Pull::Tap(_) if self.place.is_aside() => self.bring_back(cx),
            Pull::End { speed, .. } => {
                let space = self.space(window);
                let side = self.place.drop_at(speed, space, cx);
                if side.is_some() {
                    self.place.put_aside(side, cx);
                    self.rest(cx);
                }
            }
            Pull::Tap(_) if self.press.take().is_some() => self.place.resize(cx),
            Pull::Tap(_) => {
                self.press = Some(cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(SECOND_TAP).await;
                    let _ = this.update(cx, |this, cx| {
                        this.press = None;
                        this.grow(cx);
                    });
                }));
            }
        }
        cx.notify();
    }

    pub(super) fn on_small_pinch(&mut self, pinch: Pinch, window: &Window, cx: &mut Context<Self>) {
        self.press = None;
        if let Pinch::Move(_, times) = pinch
            && !self.place.is_aside()
        {
            let space = self.space(window);
            self.place.scale_small(times, space);
        }
        cx.notify();
    }

    pub(super) fn bring_back(&mut self, cx: &mut Context<Self>) {
        self.place.put_aside(None, cx);
        self.resume(cx);
        cx.notify();
    }

    pub(super) fn bar_area(&self, left: Pixels, width: Pixels, cx: &Context<Self>) -> impl IntoElement + use<> {
        let this = cx.weak_entity();
        self.bar.area(move |pull, _, cx| {
            let _ = this.update(cx, |this, cx| this.on_bar_pull(pull, left, width, cx));
        })
    }

    // The progress bar, for a screen reader. A whole percent at a time, or it would talk all the time.
    pub(super) fn speak(&self, bar: Div, cx: &Context<Self>) -> Stateful<Div> {
        let bar = bar.id("progress").aria_label(text::player::PROGRESS.get());
        let duration = self.duration();
        if duration <= 0.0 || self.is_live() {
            return bar;
        }
        let part = duration / 100.0;
        let position = self.status().map_or(0.0, |status| (status.position / part).floor() * part);
        let this = cx.weak_entity();
        bar.slides(position, 0.0..duration, SPOKEN_STEP, move |way, cx| {
            let _ = this.update(cx, |this, cx| {
                let position = this.status().map_or(0.0, |status| status.position);
                this.seek(position + way, cx);
                this.show_controls(cx);
            });
        })
    }

    pub(super) fn hold_bar(&mut self, is_held: bool, cx: &Context<Self>) {
        let to = f32::from(u8::from(is_held));
        if cx.reduce_motion() {
            self.grip = Transition::at(to);
        } else {
            self.grip.go(to, GRIP, APPEAR);
        }
    }

    fn on_bar_pull(&mut self, pull: Pull, left: Pixels, width: Pixels, cx: &mut Context<Self>) {
        let span = self.span();
        let duration = span.end - span.start;
        if !matches!(self.stage, Stage::Video) || !self.can_seek() || duration <= 0.0 {
            return;
        }
        let width = width.max(px(1.0));
        if self.is_precise() {
            return self.on_precise_bar(pull, left, width, cx);
        }
        match pull {
            Pull::Down => {
                self.hold_bar(true, cx);
                if self.are_controls_up() {
                    self.show_controls(cx);
                }
            }
            Pull::Lost => self.hold_bar(false, cx),
            Pull::Start(at) => {
                // Whoever goes back in a video that is over doesn't want the next one.
                self.up_next = UpNext::default();
                self.bar_from = self.status().map_or(0.0, |status| status.position);
                (self.has_left, self.is_back) = (false, false);
                self.sought = Some(self.bar_from);
                self.precise.begin();
                self.show_replays(true, cx);
                self.bar_start = span.start + f64::from((at.x - left) / width) * duration;
            }
            Pull::Move(way) => {
                let time = self.bar_start + f64::from(way.x / width) * duration;
                // Close to where it was, the finger can take it all back.
                let away = (time - self.bar_from) / duration * f64::from(f32::from(width));
                let is_back = self.has_left && away.abs() < TAKES_BACK;
                self.has_left |= away.abs() > TAKES_BACK * 2.0;
                if is_back && !self.is_back {
                    haptic(Haptic::Confirm);
                }
                self.is_back = is_back;
                self.sought = Some(if is_back { self.bar_from } else { time.clamp(span.start, span.end) });
                self.follow_rise(way, cx);
            }
            Pull::End { .. } => {
                self.hold_bar(false, cx);
                self.show_replays(false, cx);
                // The system took the finger for itself, or the person did, so nobody chose this place.
                if self.bar.was_taken() || take(&mut self.is_back) {
                    self.sought = None;
                }
                if let Some(time) = self.sought.take() {
                    self.seek(time, cx);
                }
                self.show_controls(cx);
            }
            Pull::Tap(at) => {
                self.hold_bar(false, cx);
                self.seek(span.start + f64::from((at.x - left) / width) * duration, cx);
                self.show_controls(cx);
            }
        }
        let last = self.times.chapter.take();
        self.tell_time();
        if self.sought.is_some() && last.is_some() && self.times.chapter != last {
            haptic(Haptic::Tick);
        }
        cx.notify();
    }
}
