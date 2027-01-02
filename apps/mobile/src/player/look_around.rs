use std::mem::replace;

use ferristube_backend::{FASTEST, GLIDE_TIME, SLOWEST};
use ferristube_gpui_sys::request_present;
use ferristube_phone_sys::{Facing, Facings, knows_facing};
use ferristube_text as text;
use ferristube_ui::icons::Icon;
use futures::StreamExt;
use gpui::{Context, Pixels, Point, Task, Window};

use super::{Player, Stage};
use crate::motion::Spring;
use crate::settings::Settings;
use crate::sheet::Entry;
use crate::touch::Pinch;

// All guessed. A finger that goes this many times as far up or down as to the side goes straight.
const STRAIGHT: f32 = 2.0;
// In degrees per second. A view that is slower than this stands still for whoever puts a finger on it.
const GLIDES: f32 = 5.0;
// In degrees. Steeper than this, turning the phone says nothing about where to the side it points.
const STEEP: f32 = 80.0;
// What a hand that holds still does all the time, in degrees.
const TREMBLE: f32 = 0.05;

// Looking around in a video that goes all around the person.
#[derive(Default)]
pub struct LookAround {
    finger: Finger,
    glide: Option<Glide>,
    is_scheduled: bool,
    // Whether the finger that is down stopped a view on its way.
    has_caught: bool,
    // Between two fingers.
    middle: Point<Pixels>,
    turning: Option<Turning>,
}

#[derive(Default)]
enum Finger {
    // It does what it does on any video.
    #[default]
    Usual,
    // It has just begun to move.
    Undecided,
    // How far it was from where it began.
    Looks(Point<Pixels>),
}

// A view that goes on after the finger has let go.
struct Glide {
    // To the right and up, in degrees from where it was let go.
    ways: [Spring; 2],
    done: [f32; 2],
}

// Following the phone.
struct Turning {
    last: Option<Facing>,
    _task: Task<()>,
}

impl LookAround {
    pub fn is_looking(&self) -> bool {
        matches!(self.finger, Finger::Looks(_))
    }

    // For a video that is over, or that nobody sees.
    pub fn rest(&mut self) {
        self.glide = None;
        self.turning = None;
        // The window may never bring the frame it was asked for.
        self.is_scheduled = false;
    }
}

impl Player {
    pub(super) fn is_sphere(&self) -> bool {
        matches!(self.stage, Stage::Video) && self.screen().is_some_and(|screen| screen.playback.is_sphere())
    }

    // Only the picture is drawn again, and no view.
    fn turn_view(&self, step: [f32; 3], window: &Window) {
        if let Some(screen) = self.screen() {
            screen.turn_view(step);
            request_present(window);
        }
    }

    fn view_scale(&self, window: &Window) -> f32 {
        let size = self.place.whole(self.space(window)).size;
        self.screen().map_or(0.0, |screen| screen.view_scale(f32::from(size.width.max(size.height))))
    }

    // With the first finger, which stops a view that still glides.
    pub(super) fn catch_view(&mut self) {
        let glide = self.around.glide.take();
        self.around.has_caught = glide.is_some_and(|glide| glide.ways[0].speed().hypot(glide.ways[1].speed()) > GLIDES);
    }

    pub(super) fn start_look(&mut self) {
        let can_look = self.place.is_whole() && self.is_sphere();
        self.around.finger = if can_look { Finger::Undecided } else { Finger::Usual };
    }

    // Decides once for each finger, as it begins to move. Straight down and up do what they do on any video: they make it
    // small, fill the screen and leave that again. Every other way looks around, and so does each finger that stops a view
    // on its way, as whoever does that is still looking around. In full screen, nothing else needs the way up.
    pub(super) fn looks(&mut self, way: Point<Pixels>) -> bool {
        if matches!(self.around.finger, Finger::Undecided) {
            let is_straight = way.y.abs() > way.x.abs() * STRAIGHT;
            let is_usual = is_straight && !(self.is_full() && way.y < Pixels::ZERO) && !self.around.has_caught;
            // Turning by the way so far would be a jump.
            self.around.finger = if is_usual { Finger::Usual } else { Finger::Looks(way) };
        }
        self.around.is_looking()
    }

    pub(super) fn look(&mut self, way: Point<Pixels>, window: &Window) {
        let Finger::Looks(last) = &mut self.around.finger else { return };
        let moved = way - replace(last, way);
        self.drag_view(moved, window);
    }

    fn drag_view(&self, moved: Point<Pixels>, window: &Window) {
        let scale = self.view_scale(window);
        self.turn_view([-f32::from(moved.x) * scale, f32::from(moved.y) * scale, 0.0], window);
    }

    // How far to the right and up something is that shows this far from the picture's middle, in degrees.
    fn angles_to(&self, away: Point<Pixels>, window: &Window) -> [f32; 2] {
        let scale = self.view_scale(window).to_radians();
        [away.x, -away.y].map(|way| (f32::from(way) * scale).atan().to_degrees())
    }

    // `speed` is the finger's, in pixels per second.
    pub(super) fn let_go_of_view(&mut self, speed: Point<f32>, window: &Window, cx: &Context<Self>) {
        self.around.finger = Finger::Usual;
        let scale = self.view_scale(window);
        let speed = [-speed.x * scale, speed.y * scale].map(|speed| speed.clamp(-FASTEST, FASTEST));
        if cx.reduce_motion() || speed[0].hypot(speed[1]) < SLOWEST {
            return;
        }
        // With an end this far away, a spring only slows down, in the same time at any speed.
        let ways = speed.map(|speed| {
            let mut way = Spring::at(0.0);
            way.throw(speed * GLIDE_TIME, speed, 1.0 / GLIDE_TIME, cx);
            way
        });
        self.around.glide = Some(Glide { ways, done: [0.0; 2] });
        self.schedule_glide(window, cx);
    }

    fn schedule_glide(&mut self, window: &Window, cx: &Context<Self>) {
        if replace(&mut self.around.is_scheduled, true) {
            return;
        }
        let this = cx.weak_entity();
        window.on_next_refresh(move |window, cx| {
            let _ = this.update(cx, |this, cx| {
                this.around.is_scheduled = false;
                this.glide(window, cx);
            });
        });
    }

    fn glide(&mut self, window: &Window, cx: &Context<Self>) {
        let Some(glide) = &mut self.around.glide else { return };
        let is_running = glide.ways.iter().any(Spring::is_running);
        let now = glide.ways.map(|way| way.value());
        let before = replace(&mut glide.done, now);
        if is_running {
            self.schedule_glide(window, cx);
        } else {
            self.around.glide = None;
        }
        self.turn_view([now[0] - before[0], now[1] - before[1], 0.0], window);
    }

    // Two fingers bring the video closer. What is between them stays there.
    pub(super) fn pinch_view(&mut self, pinch: Pinch, window: &Window, cx: &mut Context<Self>) {
        match pinch {
            Pinch::Start(middle) => {
                self.around.glide = None;
                self.around.middle = middle;
                self.controls_until = None;
                cx.notify();
            }
            Pinch::Move(middle, times) => {
                let moved = middle - replace(&mut self.around.middle, middle);
                self.drag_view(moved, window);
                let Some(view) = self.screen().map(|screen| screen.view()) else { return };
                let field = 2.0 * (view.reach() / times).atan().to_degrees();
                let away = middle - self.place.whole(self.space(window)).center();
                let before = self.angles_to(away, window);
                self.turn_view([0.0, 0.0, field - view.field], window);
                let after = self.angles_to(away, window);
                self.turn_view([before[0] - after[0], before[1] - after[1], 0.0], window);
            }
            Pinch::End => {}
        }
    }

    // Belongs in every render. The sensors only run while such a video plays, large and in sight.
    pub(super) fn follow_facing(&mut self, window: &Window, cx: &Context<Self>) {
        let is_wanted = cx.global::<Settings>().on_phone.looks_by_turning
            && self.is_visible
            && !self.outside.is_small
            && self.is_whole()
            && self.is_playing()
            && self.is_sphere();
        if is_wanted == self.around.turning.is_some() {
            return;
        }
        self.around.turning = is_wanted.then(|| {
            let task = cx.spawn_in(window, async move |this, cx| {
                let mut facings = Facings::watch();
                while let Some(facing) = facings.next().await {
                    if this.update_in(cx, |this, window, _| this.face(facing, window)).is_err() {
                        break;
                    }
                }
            });
            Turning { last: None, _task: task }
        });
    }

    // The view turns by as much as the phone did, so a finger can still turn it to anywhere else.
    fn face(&mut self, now: Facing, window: &Window) {
        let Some(turning) = &mut self.around.turning else { return };
        let Some(last) = turning.last else {
            turning.last = Some(now);
            return;
        };
        let is_steep = now.pitch.abs() > STEEP || last.pitch.abs() > STEEP;
        let right = if is_steep { 0.0 } else { (now.yaw - last.yaw + 180.0).rem_euclid(360.0) - 180.0 };
        let up = now.pitch - last.pitch;
        if right.hypot(up) < TREMBLE {
            return;
        }
        turning.last = Some(now);
        self.turn_view([right, up, 0.0], window);
    }

    // In the settings of such a video, on a phone that can feel it.
    pub(super) fn turning_entry(&self, cx: &Context<Self>) -> Option<Entry> {
        if !self.is_sphere() || !knows_facing() {
            return None;
        }
        let is_on = cx.global::<Settings>().on_phone.looks_by_turning;
        let toggle = Self::act(cx, move |_, cx| {
            Settings::change(|settings| settings.on_phone.looks_by_turning = !is_on, cx);
        });
        let name = text::player::LOOK_BY_TURNING.get();
        Some(Entry::new(Icon::Autoscroll, name, toggle).set_to(if is_on {
            text::common::ON.get()
        } else {
            text::common::OFF.get()
        }))
    }
}
