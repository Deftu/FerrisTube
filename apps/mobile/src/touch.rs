use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::prelude::*;
use gpui::{
    App, DispatchPhase, HitboxBehavior, MouseButton, MouseDownEvent, MouseUpEvent, PinchEvent, Pixels, PlatformInput,
    Point, TouchDragEvent, TouchPhase, Window, canvas, point, px,
};

// A finger that moved less than this only tapped.
pub const SLOP: Pixels = px(10.0);
// Of the time before the finger left, which decides how fast it was.
const RECENT: Duration = Duration::from_millis(60);

#[derive(Clone, Copy, Debug)]
pub enum Pull {
    // It's down, and nobody knows yet what it wants.
    Down,
    Start(Point<Pixels>),
    // How far it is from where it began.
    Move(Point<Pixels>),
    // Also when the system takes the finger away. The speed is in pixels per second.
    End { way: Point<Pixels>, speed: Point<f32> },
    Tap(Point<Pixels>),
    // The system took it away before it moved.
    Lost,
}

impl Pull {
    pub fn is_moving(self) -> bool {
        matches!(self, Self::Move(_))
    }
}

// Lives as long as the view, since the area is built anew for each frame.
#[derive(Clone, Default)]
pub struct Finger {
    held: Rc<Cell<Option<Held>>>,
    was_taken: Rc<Cell<bool>>,
}

#[derive(Clone, Copy)]
struct Held {
    start: Point<Pixels>,
    is_moving: bool,
    // Two places a moment apart.
    before: (Instant, Point<Pixels>),
    last: (Instant, Point<Pixels>),
}

impl Finger {
    // Whether the system took the last one away in the middle of what it did.
    pub fn was_taken(&self) -> bool {
        self.was_taken.get()
    }

    // Covers its parent, and takes every finger that lands on it. Whatever lies above it has to occlude it. A finger stays
    // with the area that it landed on, even if that moves away.
    pub fn area<F: Fn(Pull, &mut Window, &mut App) + 'static>(&self, listener: F) -> impl IntoElement + use<F> {
        let (held, was_taken) = (self.held.clone(), self.was_taken.clone());
        canvas(
            |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |_, hitbox, window, _| {
                window.on_mouse_event(move |event: &TouchDragEvent, phase, window, cx| {
                    if phase != DispatchPhase::Bubble {
                        return;
                    }
                    let now = (event.time, event.position);
                    if event.phase == TouchPhase::Started {
                        if hitbox.is_hovered(window) {
                            window.prevent_default();
                            cx.stop_propagation();
                            held.set(Some(Held { start: event.position, is_moving: false, before: now, last: now }));
                            listener(Pull::Down, window, cx);
                        }
                        return;
                    }
                    let Some(mut finger) = held.get() else { return };
                    cx.stop_propagation();
                    let way = event.position - finger.start;
                    if event.phase == TouchPhase::Moved {
                        if now.0 - finger.last.0 > RECENT / 4 {
                            finger.before = finger.last;
                            finger.last = now;
                        }
                        let begins = !finger.is_moving && way.magnitude() > f64::from(SLOP);
                        finger.is_moving |= begins;
                        held.set(Some(finger));
                        if begins {
                            listener(Pull::Start(finger.start), window, cx);
                        }
                        if finger.is_moving {
                            listener(Pull::Move(way), window, cx);
                        }
                        return;
                    }
                    held.set(None);
                    was_taken.set(event.phase == TouchPhase::Cancelled);
                    if finger.is_moving {
                        // Whatever took the finger away, it wasn't a throw.
                        let is_thrown = event.phase == TouchPhase::Ended;
                        let speed = if is_thrown { finger.speed(now) } else { point(0.0, 0.0) };
                        listener(Pull::End { way, speed }, window, cx);
                    } else if event.phase == TouchPhase::Ended {
                        listener(Pull::Tap(event.position), window, cx);
                    } else {
                        listener(Pull::Lost, window, cx);
                    }
                });
            },
        )
        .absolute()
        .inset_0()
    }
}

impl Held {
    fn speed(&self, now: (Instant, Point<Pixels>)) -> Point<f32> {
        let time = (now.0 - self.before.0).as_secs_f32();
        if now.0 - self.last.0 > RECENT || time <= 0.0 {
            return point(0.0, 0.0);
        }
        let way = now.1 - self.before.1;
        point(f32::from(way.x) / time, f32::from(way.y) / time)
    }
}

// Two fingers, by the place between them.
#[derive(Clone, Copy, Debug)]
pub enum Pinch {
    Start(Point<Pixels>),
    // They're this many times as far apart as the last time.
    Move(Point<Pixels>, f32),
    End,
}

// Covers its parent, beside the area of a `Finger`, and takes over once a second finger lands there.
pub fn pinch_area<F: Fn(Pinch, &mut Window, &mut App) + 'static>(
    is_held: &Rc<Cell<bool>>,
    listener: F,
) -> impl IntoElement + use<F> {
    let is_held = is_held.clone();
    canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |_, hitbox, window, _| {
            window.on_mouse_event(move |event: &PinchEvent, phase, window, cx| {
                if phase != DispatchPhase::Bubble {
                    return;
                }
                let begins = event.phase == TouchPhase::Started && hitbox.is_hovered(window);
                if !begins && !is_held.get() {
                    return;
                }
                cx.stop_propagation();
                let pinch = match event.phase {
                    TouchPhase::Started => Pinch::Start(event.position),
                    TouchPhase::Moved => Pinch::Move(event.position, 1.0 + event.delta),
                    TouchPhase::Ended | TouchPhase::Cancelled => Pinch::End,
                };
                is_held.set(!matches!(pinch, Pinch::End));
                listener(pinch, window, cx);
            });
        },
    )
    .absolute()
    .inset_0()
}

// For buttons that lie on an area which takes every finger, so that a pull can begin on them too: a tap still presses them.
pub fn pass_tap(position: Point<Pixels>, window: &Window, cx: &mut App) {
    window.defer(cx, move |window, cx| {
        let button = MouseButton::Left;
        let down = MouseDownEvent { button, position, click_count: 1, ..MouseDownEvent::default() };
        let up = MouseUpEvent { button, position, click_count: 1, ..MouseUpEvent::default() };
        window.dispatch_event(PlatformInput::MouseDown(down), cx);
        window.dispatch_event(PlatformInput::MouseUp(up), cx);
    });
}
