use std::time::Duration;

use ferristube_ui::motion::{APPEAR, Curve, Transition, VANISH};
use gpui::{App, Bounds, Edges, Pixels, Point, Size, point, px, size};

use super::tall::Tall;
use crate::motion::{RISE, RISE_CURVE, Spring};
use crate::top_bar::TOP_BAR;
use crate::video_row::ASPECT;
use crate::wide::PHONE;

// Measured in YouTube's app.
const SHRINK: Duration = Duration::from_millis(275);
const SHRINKS: Curve = Curve::new(0.4, 0.0, 0.2, 1.0);
// The page below the video is gone after this much of the way. Measured only for the way back, not under a finger.
const PAGE_FADES: f32 = 0.15;
const PULLED_PAGE_FADES: f32 = 0.5;
// Never measured.
const GROW: Duration = Duration::from_millis(275);
const GROWS: Curve = Curve::new(0.2, 0.0, 0.0, 1.0);
const SETTLE: Duration = Duration::from_millis(250);
const CLOSE: Duration = Duration::from_millis(150);
pub const FILL: Duration = Duration::from_millis(160);
// How stiff the springs are that bring the video to its place, and the small player to its corner.
const TO_PLACE: f32 = 20.0;
const TO_CORNER: f32 = 18.0;
// Around the small player.
const MARGIN: f32 = 8.0;
// Of the screen's shorter side.
const SMALL: f32 = 0.5;
// Guessed, for large screens.
const MOST_SMALL: f32 = 340.0;
pub const RADIUS: f32 = 12.0;
// What stays on the screen of a small player that is put aside.
pub const HANDLE: f32 = 32.0;
// Of the screen's height, which an upright or square video takes at most, so that some of the page shows below it.
// Guessed, like the time it takes.
const TALLEST: f32 = 0.58;
const UNFOLD: Duration = Duration::from_millis(250);
// In pixels per second. A faster finger decides by its direction alone.
const THROW: f32 = 600.0;
// Of the way, for a slower one.
const FAR: f32 = 0.3;
// Of the screen's height, for a finger that fills the screen with the video or leaves that again. It decides after a share
// of that way.
const FULL_WAY: f32 = 0.35;
const FULL_FAR: f32 = 0.7;
// How much larger or smaller the picture gets under that finger.
const GIVES: f32 = 0.12;

// Where the video is: across the page, in a corner, or on its way between them.
pub struct Place {
    // 0 is small, 1 across the page.
    shown: Spring,
    // Whether a finger moves it, or has thrown it.
    is_pulled: bool,
    // 0 is below the screen, 1 in its place.
    risen: Transition,
    // 0 leaves room for the page below, 1 fills the screen.
    filled: Transition,
    pub tall: Tall,
    // What a finger that pulls the video up or, in full screen, down has done of its way.
    stretched: Spring,
    // Which part of the free room is on the left of the small player, and which above it.
    left: Spring,
    top: Spring,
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
    // From where to where the video goes on its page, which can have others beside it.
    pub left: Pixels,
    pub across: Pixels,
    pub is_beside: bool,
    // At the right of a video that fills the screen.
    pub chat: Pixels,
    // What the tabs take, beside a page and below it.
    pub rail: Pixels,
    pub bar: Pixels,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    pub picture: Bounds<Pixels>,
    pub radius: Pixels,
    // How much of the page shows, and how far below its place it is.
    pub shown: f32,
    pub below: Pixels,
    pub opacity: f32,
    // Of the page below the video, which is gone long before the video is small.
    pub page: f32,
}

impl Place {
    pub fn new() -> Self {
        Self {
            shown: Spring::at(1.0),
            is_pulled: false,
            risen: Transition::at(0.0),
            filled: Transition::at(0.0),
            tall: Tall::default(),
            stretched: Spring::at(0.0),
            left: Spring::at(1.0),
            top: Spring::at(1.0),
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
        go(&mut self.risen, 1.0, RISE, RISE_CURVE, cx);
    }

    pub fn show(&mut self, is_whole: bool, cx: &App) {
        let (to, time, curve) = if is_whole { (1.0, GROW, GROWS) } else { (0.0, SHRINK, SHRINKS) };
        self.is_pulled = false;
        self.shown.glide(to, time, curve, cx);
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

    // Neither coming, nor growing, nor going away.
    pub fn is_settled(&self) -> bool {
        !self.shown.is_running() && !self.risen.is_running() && !self.fading.is_running()
    }

    pub fn aside(&self) -> Option<Side> {
        self.aside
    }

    pub fn is_moving(&self) -> bool {
        let timed = [&self.risen, &self.filled, &self.width, &self.away, &self.fading, &self.tall.grown];
        let springs = [&self.shown, &self.stretched, &self.left, &self.top];
        timed.into_iter().any(Transition::is_running) || springs.into_iter().any(Spring::is_running)
    }

    // How wide the small player is at least and at most.
    fn widths(screen: Screen) -> (Pixels, Pixels) {
        let Screen { size: whole, safe, rail, .. } = screen;
        let room = whole.width - safe.left - safe.right - rail - px(2.0 * MARGIN);
        let least = (whole.width.min(whole.height) * SMALL).min(px(MOST_SMALL));
        (least, room.min(whole.height * 0.5 * ASPECT).max(least))
    }

    fn small(&self, screen: Screen) -> Bounds<Pixels> {
        let Screen { size: whole, safe, rail, bar, .. } = screen;
        let (least, most) = Self::widths(screen);
        let width = least + (most - least) * self.width.value();
        let shape = size(width, width / ASPECT);
        let first = point(safe.left + rail + px(MARGIN), safe.top + px(TOP_BAR + MARGIN));
        let last = point(
            whole.width - safe.right - px(MARGIN) - shape.width,
            whole.height - safe.bottom - bar - px(MARGIN) - shape.height,
        );
        let corner = point(
            first.x + (last.x - first.x) * self.left.value(),
            first.y + (last.y - first.y).max(px(0.0)) * self.top.value(),
        );
        let away = match self.aside {
            Some(Side::Left) => rail + px(HANDLE) - corner.x - shape.width,
            Some(Side::Right) | None => whole.width - px(HANDLE) - corner.x,
        };
        Bounds { origin: corner + self.held + point(away * self.away.value(), px(0.0)), size: shape }
    }

    pub fn whole(&self, screen: Screen) -> Bounds<Pixels> {
        self.across(self.tall.shown(), screen)
    }

    // That much taller than a usual one.
    fn across(&self, extra: Pixels, screen: Screen) -> Bounds<Pixels> {
        let Screen { size: whole, safe, left, across, chat, .. } = screen;
        let height = (across / ASPECT + extra).min(whole.height - safe.top);
        let filled = self.filled.value();
        let top = safe.top * (1.0 - filled);
        let height = height + (whole.height - height) * filled;
        let width = across + (whole.width - chat - across) * filled;
        Bounds { origin: point(left * (1.0 - filled), top), size: size(width, height) }
    }

    // The page is laid out once, right below a video of the usual height, and only shown elsewhere.
    pub fn page_top(screen: Screen) -> Pixels {
        let Screen { size: whole, safe, across, .. } = screen;
        safe.top + (across / ASPECT).min(whole.height - safe.top)
    }

    pub fn page_shift(&self, screen: Screen) -> Pixels {
        self.across(self.tall.free(), screen).bottom() - Self::page_top(screen) - self.tall.room
    }

    // How much taller than usual a video is that is `aspect` times as wide as it is high.
    pub fn extra(aspect: f32, screen: Screen) -> Pixels {
        // Beside others, all of them have the same room.
        if screen.is_beside {
            return px(0.0);
        }
        let Size { width, height } = screen.size;
        // A phone on its side only shows the page once it's held upright again.
        let (width, height) = if width > height && height < px(PHONE) { (height, width) } else { (width, height) };
        ((width / aspect).min(height * TALLEST) - width / ASPECT).max(px(0.0))
    }

    pub fn unfold(&mut self, extra: Pixels, cx: &App) {
        let is_seen = self.shown.value() == 1.0 && self.filled.value() == 0.0;
        self.tall.go(extra, if is_seen && !cx.reduce_motion() { UNFOLD } else { Duration::ZERO }, GROWS);
    }

    // Follows the phone at once when it has turned, as the system moves the whole screen then.
    pub fn fill(&mut self, is_full: bool, is_turned: bool, cx: &App) {
        self.stretched = Spring::at(0.0);
        let to = f32::from(u8::from(is_full));
        if is_turned {
            self.filled = Transition::at(to);
        } else {
            go(&mut self.filled, to, FILL, APPEAR, cx);
        }
    }

    // On its way between the page and the whole screen.
    pub fn is_filling(&self) -> bool {
        self.filled.is_running()
    }

    pub fn is_full(&self) -> bool {
        self.filled.target() == 1.0
    }

    // `way` is how far the finger is in the direction that changes something.
    pub fn stretch(&mut self, way: Pixels, screen: Screen) {
        self.stretched = Spring::at((way / (screen.size.height * FULL_WAY)).clamp(0.0, 1.0));
    }

    // Returns whether that was far or fast enough.
    pub fn let_go_of_stretch(&mut self, speed: f32, cx: &App) -> bool {
        let stretched = self.stretched.value();
        self.stretched.throw(0.0, 0.0, TO_PLACE, cx);
        if speed.abs() > THROW { speed > 0.0 } else { stretched > FULL_FAR }
    }

    pub fn spot(&self, screen: Screen) -> Spot {
        let shown = self.shown.value();
        let below = screen.size.height * (1.0 - self.risen.value());
        let (small, whole) = (self.small(screen), self.whole(screen));
        let mix = |from: Pixels, to: Pixels| from + (to - from) * shown;
        let picture = Bounds {
            origin: point(mix(small.origin.x, whole.origin.x), mix(small.origin.y, whole.origin.y) + below),
            size: size(mix(small.size.width, whole.size.width), mix(small.size.height, whole.size.height)),
        };
        let gives = GIVES * self.stretched.value() * if self.is_full() { -1.0 } else { 1.0 };
        let picture = Bounds::centered_at(picture.center(), picture.size.map(|side| side * (1.0 + gives)));
        let fades = if self.is_pulled { PULLED_PAGE_FADES } else { PAGE_FADES };
        let page = 1.0 - ((1.0 - shown) / fades).clamp(0.0, 1.0);
        Spot { picture, radius: px(RADIUS * (1.0 - shown)), shown, below, opacity: self.fading.value(), page }
    }

    // How far the small one is below the whole one, which is how far a finger pulls it down.
    fn way(&self, screen: Screen) -> Pixels {
        (self.small(screen).origin.y - self.whole(screen).origin.y).max(px(120.0))
    }

    pub fn pull(&mut self, down: Pixels, screen: Screen) {
        // It's never quite small before the finger lets go, as the small player has gestures of its own.
        let share = (down / self.way(screen)).clamp(0.0, 0.999);
        self.is_pulled = true;
        self.shown = Spring::at(1.0 - share);
    }

    // Returns whether it became small. It goes on as fast as the finger was.
    pub fn let_go(&mut self, down: Pixels, speed: f32, screen: Screen, cx: &App) -> bool {
        let is_small = if speed.abs() > THROW { speed > 0.0 } else { down / self.way(screen) > FAR };
        let to = if is_small { 0.0 } else { 1.0 };
        self.shown.throw(to, -speed / f32::from(self.way(screen)), TO_PLACE, cx);
        is_small
    }

    // For the back gesture, which goes a part of the way only.
    pub fn lean(&mut self, share: f32) {
        self.is_pulled = true;
        self.shown = Spring::at(1.0 - share);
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
        let room = self.start_from(now, room, screen);
        let share = |speed: f32, room: Pixels| if room > px(1.0) { speed / f32::from(room) } else { 0.0 };
        self.left.throw(f32::from(u8::from(side)), share(speed.x, room.x), TO_CORNER, cx);
        self.top.throw(f32::from(u8::from(low)), share(speed.y, room.y), TO_CORNER, cx);
        (is_over || (is_thrown && was_there)).then_some(if side { Side::Right } else { Side::Left })
    }

    // Turns where the finger left it into shares of the room, from where it glides on. Returns the room.
    fn start_from(&mut self, now: Bounds<Pixels>, settled: Bounds<Pixels>, screen: Screen) -> Point<Pixels> {
        let Screen { size: whole, safe, rail, bar, .. } = screen;
        let room = point(
            whole.width - safe.left - safe.right - rail - px(2.0 * MARGIN) - now.size.width,
            whole.height - safe.top - safe.bottom - bar - px(TOP_BAR + 2.0 * MARGIN) - now.size.height,
        );
        let share = |way: Pixels, room: Pixels, last: f32| {
            if room > px(1.0) { last + way / room } else { last }
        };
        let left = share(now.origin.x - settled.origin.x, room.x, self.left.value());
        let top = share(now.origin.y - settled.origin.y, room.y, self.top.value());
        self.left = Spring::at(left);
        self.top = Spring::at(top);
        room
    }

    pub fn put_aside(&mut self, side: Option<Side>, cx: &App) {
        // It comes back from the side that it went to.
        if side.is_some() {
            self.aside = side;
        }
        go(&mut self.away, f32::from(u8::from(side.is_some())), SETTLE, APPEAR, cx);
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

    // Under two fingers.
    pub fn scale_small(&mut self, times: f32, screen: Screen) {
        let (least, most) = Self::widths(screen);
        if most - least > px(1.0) {
            let width = (least + (most - least) * self.width.value()) * times;
            let share = ((width - least) / (most - least)).clamp(0.0, 1.0);
            self.width = Transition::at(share);
            // Two taps then lead to the size that is further away.
            self.is_large = share > 0.5;
        }
    }

    pub fn resize(&mut self, cx: &App) {
        self.is_large = !self.is_large;
        go(&mut self.width, f32::from(u8::from(self.is_large)), SETTLE, APPEAR, cx);
    }
}

fn go(value: &mut Transition, to: f32, time: Duration, curve: Curve, cx: &App) {
    if cx.reduce_motion() {
        *value = Transition::at(to);
    } else {
        value.go(to, time, curve);
    }
}
