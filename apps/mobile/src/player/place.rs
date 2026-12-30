use std::time::Duration;

use ferristube_ui::motion::{APPEAR, SLIDE, Transition, VANISH};
use gpui::{App, Bounds, Edges, Pixels, Point, Size, point, px, size};

use crate::tabs::TABS;
use crate::top_bar::TOP_BAR;
use crate::video_row::ASPECT;

const OPEN: Duration = Duration::from_millis(300);
const SHRINK: Duration = Duration::from_millis(250);
const SETTLE: Duration = Duration::from_millis(250);
const CLOSE: Duration = Duration::from_millis(150);
// Around the small player.
const MARGIN: f32 = 12.0;
// Of the screen's shorter side.
const SMALL: f32 = 0.55;
pub const RADIUS: f32 = 12.0;
// What stays on the screen of a small player that is put aside.
pub const HANDLE: f32 = 32.0;
// In pixels per second. A faster finger decides by its direction alone.
const THROW: f32 = 600.0;
// Of the way, for a slower one.
const FAR: f32 = 0.3;

// Where the video is: across the page, in a corner, or on its way between them.
pub struct Place {
    // 0 is small, 1 across the page.
    shown: Transition,
    // 0 is below the screen, 1 in its place.
    risen: Transition,
    // Which part of the free room is on the left of the small player, and which above it.
    left: Transition,
    top: Transition,
    width: Transition,
    is_large: bool,
    aside: Option<Side>,
    away: Transition,
    // Of a small player that a finger holds, from its place in the corner.
    held: Point<Pixels>,
    fading: Transition,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

// What there is room for, which changes with the phone's direction.
#[derive(Clone, Copy, Debug)]
pub struct Screen {
    pub size: Size<Pixels>,
    pub safe: Edges<Pixels>,
}

#[derive(Clone, Copy, Debug)]
pub struct Spot {
    pub picture: Bounds<Pixels>,
    pub radius: Pixels,
    // How much of the page shows, and how far below its place it is.
    pub shown: f32,
    pub below: Pixels,
    pub opacity: f32,
}

impl Place {
    pub fn new() -> Self {
        Self {
            shown: Transition::at(1.0),
            risen: Transition::at(0.0),
            left: Transition::at(1.0),
            top: Transition::at(1.0),
            width: Transition::at(0.0),
            is_large: false,
            aside: None,
            away: Transition::at(0.0),
            held: Point::default(),
            fading: Transition::at(1.0),
        }
    }

    // Comes up from below, or grows if it's small already.
    pub fn open(&mut self, is_there: bool, cx: &App) {
        self.aside = None;
        self.away = Transition::at(0.0);
        self.fading = Transition::at(1.0);
        if is_there {
            return self.show(true, cx);
        }
        *self = Self::new();
        go(&mut self.risen, 1.0, OPEN, cx);
    }

    pub fn show(&mut self, is_whole: bool, cx: &App) {
        let (to, time) = if is_whole { (1.0, OPEN) } else { (0.0, SHRINK) };
        go(&mut self.shown, to, time, cx);
    }

    pub fn close(&mut self, cx: &App) {
        self.fading.go(0.0, if cx.reduce_motion() { Duration::from_millis(1) } else { CLOSE }, VANISH);
    }

    pub fn is_gone(&self) -> bool {
        self.fading.target() == 0.0 && !self.fading.is_running()
    }

    // Whether it's across the page, or about to be.
    pub fn is_whole(&self) -> bool {
        self.shown.target() == 1.0
    }

    pub fn aside(&self) -> Option<Side> {
        self.aside
    }

    pub fn is_moving(&self) -> bool {
        let all = [&self.shown, &self.risen, &self.left, &self.top, &self.width, &self.away, &self.fading];
        all.into_iter().any(Transition::is_running)
    }

    fn small(&self, screen: Screen) -> Bounds<Pixels> {
        let Screen { size: whole, safe } = screen;
        let room = whole.width - safe.left - safe.right - px(2.0 * MARGIN);
        let least = whole.width.min(whole.height) * SMALL;
        let most = room.min(whole.height * 0.5 * ASPECT);
        let width = least + (most - least).max(px(0.0)) * self.width.value();
        let shape = size(width, width / ASPECT);
        let first = point(safe.left + px(MARGIN), safe.top + px(TOP_BAR + MARGIN));
        let last = point(
            whole.width - safe.right - px(MARGIN) - shape.width,
            whole.height - safe.bottom - px(TABS + MARGIN) - shape.height,
        );
        let corner = point(
            first.x + (last.x - first.x) * self.left.value(),
            first.y + (last.y - first.y).max(px(0.0)) * self.top.value(),
        );
        let away = match self.aside {
            Some(Side::Left) => px(HANDLE) - corner.x - shape.width,
            Some(Side::Right) | None => whole.width - px(HANDLE) - corner.x,
        };
        Bounds { origin: corner + self.held + point(away * self.away.value(), px(0.0)), size: shape }
    }

    pub fn whole(screen: Screen) -> Bounds<Pixels> {
        let Screen { size: whole, safe } = screen;
        let height = (whole.width / ASPECT).min(whole.height - safe.top);
        Bounds { origin: point(px(0.0), safe.top), size: size(whole.width, height) }
    }

    pub fn spot(&self, screen: Screen) -> Spot {
        let shown = self.shown.value();
        let below = screen.size.height * (1.0 - self.risen.value());
        let (small, whole) = (self.small(screen), Self::whole(screen));
        let mix = |from: Pixels, to: Pixels| from + (to - from) * shown;
        let picture = Bounds {
            origin: point(mix(small.origin.x, whole.origin.x), mix(small.origin.y, whole.origin.y) + below),
            size: size(mix(small.size.width, whole.size.width), mix(small.size.height, whole.size.height)),
        };
        Spot { picture, radius: px(RADIUS * (1.0 - shown)), shown, below, opacity: self.fading.value() }
    }

    // How far the small one is below the whole one, which is how far a finger pulls it down.
    fn way(&self, screen: Screen) -> Pixels {
        (self.small(screen).origin.y - Self::whole(screen).origin.y).max(px(120.0))
    }

    pub fn pull(&mut self, down: Pixels, screen: Screen) {
        // It's never quite small before the finger lets go, as the small player has gestures of its own.
        let share = (down / self.way(screen)).clamp(0.0, 0.999);
        self.shown = Transition::at(1.0 - share);
    }

    // Returns whether it became small.
    pub fn let_go(&mut self, down: Pixels, speed: f32, screen: Screen, cx: &App) -> bool {
        let is_small = if speed.abs() > THROW { speed > 0.0 } else { down / self.way(screen) > FAR };
        self.show(!is_small, cx);
        is_small
    }

    // For the back gesture, which goes a part of the way only.
    pub fn lean(&mut self, share: f32) {
        self.shown = Transition::at(1.0 - share);
    }

    pub fn carry(&mut self, way: Point<Pixels>) {
        self.held = way;
    }

    // Goes to the nearest corner. Returns the side if it was thrown or put over the edge.
    pub fn drop_at(&mut self, speed: Point<f32>, screen: Screen, cx: &App) -> Option<Side> {
        let now = self.small(screen);
        self.held = Point::default();
        let settled = self.small(screen);
        let room = Bounds { origin: settled.origin, size: settled.size };
        let is_thrown = speed.x.abs() > 2.0 * THROW && speed.x.abs() > 2.0 * speed.y.abs();
        let middle = now.center();
        let side = if speed.x.abs() > THROW { speed.x > 0.0 } else { middle.x > screen.size.width / 2.0 };
        let low = if speed.y.abs() > THROW { speed.y > 0.0 } else { middle.y > screen.size.height / 2.0 };
        let was_there = (self.left.target() == 1.0) == side;
        let is_over = middle.x < px(0.0) || middle.x > screen.size.width;
        self.start_from(now, room, screen);
        go(&mut self.left, f32::from(u8::from(side)), SETTLE, cx);
        go(&mut self.top, f32::from(u8::from(low)), SETTLE, cx);
        (is_over || (is_thrown && was_there)).then_some(if side { Side::Right } else { Side::Left })
    }

    // Turns where the finger left it into shares of the room, from where it glides on.
    fn start_from(&mut self, now: Bounds<Pixels>, settled: Bounds<Pixels>, screen: Screen) {
        let Screen { size: whole, safe } = screen;
        let room = point(
            whole.width - safe.left - safe.right - px(2.0 * MARGIN) - now.size.width,
            whole.height - safe.top - safe.bottom - px(TOP_BAR + TABS + 2.0 * MARGIN) - now.size.height,
        );
        let share = |way: Pixels, room: Pixels, last: f32| {
            if room > px(1.0) { last + way / room } else { last }
        };
        let left = share(now.origin.x - settled.origin.x, room.x, self.left.value());
        let top = share(now.origin.y - settled.origin.y, room.y, self.top.value());
        self.left = Transition::at(left);
        self.top = Transition::at(top);
    }

    pub fn put_aside(&mut self, side: Option<Side>, cx: &App) {
        // It comes back from the side that it went to.
        if side.is_some() {
            self.aside = side;
        }
        go(&mut self.away, f32::from(u8::from(side.is_some())), SETTLE, cx);
    }

    // Called once it came back.
    pub fn settle(&mut self) {
        if self.away.target() == 0.0 && !self.away.is_running() {
            self.aside = None;
        }
    }

    pub fn is_aside(&self) -> bool {
        self.away.target() == 1.0
    }

    pub fn resize(&mut self, cx: &App) {
        self.is_large = !self.is_large;
        go(&mut self.width, f32::from(u8::from(self.is_large)), SETTLE, cx);
    }
}

fn go(value: &mut Transition, to: f32, time: Duration, cx: &App) {
    if cx.reduce_motion() {
        *value = Transition::at(to);
    } else {
        value.go(to, time, if time == OPEN { SLIDE } else { APPEAR });
    }
}
