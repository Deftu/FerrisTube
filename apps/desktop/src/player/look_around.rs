use std::time::Instant;

use ferristube_gpui_sys::request_present;
use ferristube_player::View;
use gpui::prelude::*;
use gpui::{
    Bounds, Context, CursorStyle, DispatchPhase, Div, ElementId, MouseButton, MouseMoveEvent, Pixels, Point,
    ScrollDelta, ScrollEvent, Stateful, Transformation, Window, canvas, div, percentage, point, px, size,
};

use super::view::{PlayerView, Shape, Stage};
use crate::icons::Icon;
use crate::key_hint::KeyHint;
use crate::shortcuts::Shortcut;
use crate::theme::{black, white};

// Degrees along the longer side, as on the website.
const FIELDS: [f32; 2] = [30.0, 120.0];
const STEEPEST: f32 = 90.0;
// In a second, for a view of 100 degrees. A closer look turns more slowly.
const TURN: f32 = 70.0;
const ZOOM: f32 = 50.0;
const USUAL_FIELD: f32 = 100.0;
// How long it takes to get most of the way to another speed, in seconds.
const START_TIME: f32 = 0.08;
const GLIDE_TIME: f32 = 0.28;
const WHEEL_TIME: f32 = 0.06;
const SLOWEST: f32 = 1.0;
const FASTEST: f32 = 900.0;
// After a pause, everything goes on from where it is.
const LONGEST_STEP: f32 = 0.05;
// A press that moves less than this is a click.
const SLACK: f64 = 4.0;
// The pointer has to be moving when it lets go.
const LAST_MOVE: f32 = 0.05;
const NOTCH: f32 = 8.0;
const WHEEL_LINE: f32 = 40.0;

const PAD: f32 = 50.0;
const LARGE_PAD: f32 = 75.0;
const PAD_TOP: f32 = 12.0;
const PAD_LEFT: f32 = 12.0;
const UNDER_TITLE: f32 = 48.0;
const UNDER_LABEL: f32 = 36.0;
const PAD_OPACITY: f32 = 0.6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    Up,
    Left,
    Down,
    Right,
    Closer,
    Wider,
}

#[derive(Clone, Debug, PartialEq)]
enum Holder {
    Key(String),
    Pad,
}

// Looking around in a video that goes all around the person.
#[derive(Default)]
pub struct LookAround {
    drag: Option<Drag>,
    held: Vec<(Way, Holder)>,
    // To the right, up and wider, in degrees per second.
    speed: [f32; 3],
    // Where the wheel wants the field of view to go.
    field: Option<f32>,
    stepped_at: Option<Instant>,
    is_scheduled: bool,
}

struct Drag {
    start: Point<Pixels>,
    last: Point<Pixels>,
    moved_at: Instant,
    is_moving: bool,
}

impl Way {
    pub fn of(shortcut: Shortcut) -> Option<Self> {
        Some(match shortcut {
            Shortcut::LookUp => Self::Up,
            Shortcut::LookLeft => Self::Left,
            Shortcut::LookDown => Self::Down,
            Shortcut::LookRight => Self::Right,
            Shortcut::LookCloser => Self::Closer,
            Shortcut::LookWider => Self::Wider,
            _ => return None,
        })
    }

    fn speed(self) -> [f32; 3] {
        match self {
            Self::Up => [0.0, TURN, 0.0],
            Self::Left => [-TURN, 0.0, 0.0],
            Self::Down => [0.0, -TURN, 0.0],
            Self::Right => [TURN, 0.0, 0.0],
            Self::Closer => [0.0, 0.0, -ZOOM],
            Self::Wider => [0.0, 0.0, ZOOM],
        }
    }
}

impl LookAround {
    pub fn is_dragged(&self) -> bool {
        self.drag.as_ref().is_some_and(|drag| drag.is_moving)
    }

    fn is_moving(&self) -> bool {
        self.field.is_some() || !self.held.is_empty() || self.speed != [0.0; 3]
    }

    fn stop(&mut self) {
        // A frame that another window was asked for may never come, so that isn't kept either.
        *self = Self::default();
    }

    // How far to turn and to zoom in `seconds`.
    fn step(&mut self, view: View, seconds: f32, is_still: bool) -> [f32; 3] {
        let mut wanted = [0.0; 3];
        for (way, _) in &self.held {
            wanted.iter_mut().zip(way.speed()).for_each(|(wanted, speed)| *wanted += speed);
        }
        let closeness = view.field / USUAL_FIELD;
        wanted[0] *= closeness;
        wanted[1] *= closeness;
        let time = if self.held.is_empty() { GLIDE_TIME } else { START_TIME };
        let share = if is_still { 1.0 } else { 1.0 - (-seconds / time).exp() };
        for (speed, wanted) in self.speed.iter_mut().zip(wanted) {
            *speed += (wanted - *speed) * share;
            if wanted == 0.0 && speed.abs() < SLOWEST {
                *speed = 0.0;
            }
        }
        let mut step = self.speed.map(|speed| speed * seconds);
        if let Some(field) = self.field {
            let left = field - view.field;
            let is_there = is_still || left.abs() < 0.05;
            step[2] = if is_there { left } else { left * (1.0 - (-seconds / WHEEL_TIME).exp()) };
            if is_there {
                self.field = None;
            }
        }
        step
    }
}

impl PlayerView {
    pub fn is_sphere(&self) -> bool {
        matches!(self.stage, Stage::Video) && self.screen().is_some_and(|screen| screen.playback.is_sphere())
    }

    fn turn(&mut self, [right, up, wider]: [f32; 3], window: &Window) {
        let Some(screen) = self.screen() else { return };
        screen.change_view(|view| {
            view.yaw = (view.yaw + right + 180.0).rem_euclid(360.0) - 180.0;
            view.pitch = (view.pitch + up).clamp(-STEEPEST, STEEPEST);
            view.field = (view.field + wider).clamp(FIELDS[0], FIELDS[1]);
        });
        // The light around the video follows it, also while the video is paused.
        self.glow.on_picture();
        request_present(window);
    }

    pub(super) fn grab_view(&mut self, at: Point<Pixels>) {
        if self.is_sphere() && !self.is_pip() {
            self.around.speed = [0.0; 3];
            self.around.drag = Some(Drag { start: at, last: at, moved_at: Instant::now(), is_moving: false });
        }
    }

    fn drag_view(&mut self, at: Point<Pixels>, window: &Window, cx: &mut Context<Self>) {
        let (Some(view), longer) = (self.screen().map(|screen| screen.view()), self.area.width.max(self.area.height))
        else {
            return;
        };
        let Some(drag) = &mut self.around.drag else { return };
        if !drag.is_moving {
            if (at - drag.start).magnitude() < SLACK {
                return;
            }
            drag.is_moving = true;
            drag.last = at;
            drag.moved_at = Instant::now();
            // Holding the button still would play faster.
            self.hold.take_if(|hold| !hold.is_fast());
            cx.notify();
            return;
        }
        // What is in the middle stays under the pointer.
        let scale = (2.0 * view.reach() / f32::from(longer).max(1.0)).to_degrees();
        let moved = at - drag.last;
        let turned = [-f32::from(moved.x) * scale, f32::from(moved.y) * scale, 0.0];
        let seconds = drag.moved_at.elapsed().as_secs_f32().max(0.001);
        (drag.last, drag.moved_at) = (at, Instant::now());
        // A single jerk of the hand counts less than where it was going.
        let share = 1.0 - (-seconds / 0.04).exp();
        for (speed, turned) in self.around.speed.iter_mut().zip(turned) {
            *speed += ((turned / seconds).clamp(-FASTEST, FASTEST) - *speed) * share;
        }
        self.turn(turned, window);
    }

    // Returns whether the press was more than a click.
    pub(super) fn release_view(&mut self, window: &Window, cx: &mut Context<Self>) -> bool {
        self.around.held.retain(|(_, holder)| *holder != Holder::Pad);
        let Some(drag) = self.around.drag.take().filter(|drag| drag.is_moving) else { return false };
        if cx.reduce_motion() || drag.moved_at.elapsed().as_secs_f32() > LAST_MOVE {
            self.around.speed = [0.0; 3];
        }
        self.schedule_turn(window, cx);
        self.wake(cx);
        true
    }

    pub(super) fn hold_view(&mut self, way: Way, key: &str, window: &Window, cx: &mut Context<Self>) {
        self.hold_way(way, Holder::Key(key.to_owned()), window, cx);
    }

    fn hold_way(&mut self, way: Way, holder: Holder, window: &Window, cx: &mut Context<Self>) {
        self.around.field = None;
        self.around.held.retain(|(_, held_by)| *held_by != holder);
        self.around.held.push((way, holder));
        self.schedule_turn(window, cx);
    }

    // Returns whether the key was one of these.
    pub(super) fn release_view_key(&mut self, key: &str) -> bool {
        let before = self.around.held.len();
        self.around.held.retain(|(_, holder)| !matches!(holder, Holder::Key(held) if held == key));
        self.around.held.len() < before
    }

    pub(super) fn let_go_of_view(&mut self) {
        self.around.stop();
    }

    pub(super) fn zoom_view(&mut self, event: &ScrollEvent, window: &Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        let Some(view) = self.screen().map(|screen| screen.view()) else { return };
        let notches = match event.delta {
            ScrollDelta::Lines(lines) => lines.y.signum() * f32::from(lines.y != 0.0),
            ScrollDelta::Pixels(pixels) => (f32::from(pixels.y) / WHEEL_LINE).clamp(-1.0, 1.0),
        };
        let field = self.around.field.unwrap_or(view.field) - notches * NOTCH;
        self.around.field = Some(field.clamp(FIELDS[0], FIELDS[1]));
        self.schedule_turn(window, cx);
    }

    fn schedule_turn(&mut self, window: &Window, cx: &Context<Self>) {
        if self.around.is_scheduled || !self.around.is_moving() {
            return;
        }
        self.around.is_scheduled = true;
        let this = cx.weak_entity();
        window.on_next_refresh(move |window, cx| {
            let _ = this.update(cx, |this, cx| this.step_view(window, cx));
        });
    }

    fn step_view(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.around.is_scheduled = false;
        let now = Instant::now();
        let last = self.around.stepped_at.replace(now);
        // While it's dragged, the speed is only for when it's let go.
        if self.around.is_dragged() || !self.is_sphere() {
            self.around.stepped_at = None;
            return;
        }
        let seconds = last.map_or(0.0, |last| (now - last).as_secs_f32().min(LONGEST_STEP));
        let Some(view) = self.screen().map(|screen| screen.view()) else { return };
        let step = self.around.step(view, seconds, cx.reduce_motion());
        self.turn(step, window);
        if self.around.is_moving() {
            self.schedule_turn(window, cx);
        } else {
            self.around.stepped_at = None;
            self.wake(cx);
        }
    }

    pub(super) fn view_cursor(&self) -> Option<CursorStyle> {
        let is_free = self.is_sphere() && self.shape == Shape::Page && self.menu.is_none();
        is_free.then(|| if self.around.is_dragged() { CursorStyle::ClosedHand } else { CursorStyle::OpenHand })
    }

    // The pointer can leave the player while it drags the view.
    pub(super) fn watch_view_drag(cx: &Context<Self>) -> impl IntoElement + use<> {
        let this = cx.weak_entity();
        canvas(
            |_, _, _| (),
            move |_, (), window, _| {
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                    if phase == DispatchPhase::Capture && event.pressed_button == Some(MouseButton::Left) {
                        let _ = this.update(cx, |this, cx| this.drag_view(event.position, window, cx));
                    }
                });
            },
        )
        .absolute()
        .size_0()
    }

    // Where the arrow pad is in the player, if there is one.
    pub(super) fn pad_place(&self, is_large: bool) -> Option<Bounds<Pixels>> {
        let is_shown = self.is_sphere()
            && self.shape == Shape::Page
            && self.menu.is_none()
            && !self.are_stats_open
            && !self.has_ended()
            && !self.progress.has_strip();
        let label = if self.is_promotion_shown() { UNDER_LABEL } else { 0.0 };
        let top = PAD_TOP + self.below_title(UNDER_TITLE) + label;
        let side = px(if is_large { LARGE_PAD } else { PAD });
        is_shown.then(|| Bounds::new(point(px(PAD_LEFT), px(top)), size(side, side)))
    }

    pub(super) fn render_view_pad(&self, window: &Window, cx: &Context<Self>) -> Option<Stateful<Div>> {
        let place = self.pad_place(window.is_fullscreen())?;
        let side = f32::from(place.size.width);
        let third = side / 3.0;
        let arrow = |id: &'static str, way: Way, label: KeyHint, turn: f32, left: f32, top: f32| {
            div()
                .id(ElementId::from(id))
                .absolute()
                .left(px(left))
                .top(px(top))
                .size(px(third))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .cursor_pointer()
                .hover(|style| style.bg(white(0.2)))
                .tooltip(label.tooltip())
                .child(
                    Icon::ExpandLess
                        .view(third * 1.1, white(1.0))
                        .with_transformation(Transformation::rotate(percentage(turn))),
                )
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, window, cx| {
                        window.focus(&this.focus, cx);
                        this.hold_way(way, Holder::Pad, window, cx);
                        cx.stop_propagation();
                    }),
                )
        };
        let edge = side * 0.04;
        let far = side - third - edge;
        let pad = div()
            .id("view-pad")
            .absolute()
            .left(place.origin.x)
            .top(place.origin.y)
            .size(px(side))
            .rounded_full()
            .bg(black(0.6))
            .opacity(PAD_OPACITY * self.uncovered())
            .hover(|style| style.opacity(1.0))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(arrow("look-up", Way::Up, ("Look up", Shortcut::LookUp).into(), 0.0, third, edge))
            .child(arrow("look-right", Way::Right, ("Look right", Shortcut::LookRight).into(), 0.25, far, third))
            .child(arrow("look-down", Way::Down, ("Look down", Shortcut::LookDown).into(), 0.5, third, far))
            .child(arrow("look-left", Way::Left, ("Look left", Shortcut::LookLeft).into(), 0.75, edge, third));
        (self.uncovered() > 0.0).then_some(pad)
    }
}
