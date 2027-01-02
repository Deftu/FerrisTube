// Added for FerrisTube. See PATCHES.md.
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use crate::{
    App, Bounds, Change, ContentMask, Corners, DispatchPhase, Growth, Hitbox, Hsla, LongPressEvent, Pixels, Point,
    PressEvent, TouchPhase, Window, fill,
};

// Of Android's own ripple. A finger that begins to scroll in the first moment never shows one.
const WAIT: Duration = Duration::from_millis(60);
const APPEAR: Duration = Duration::from_millis(75);
const GROW: Duration = Duration::from_millis(225);
const LEAVE: Duration = Duration::from_millis(200);
const SMALLEST: f32 = 0.3;

/// How an element looks while a finger is on it, see
/// [`StatefulInteractiveElement::pressed`](crate::StatefulInteractiveElement::pressed).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PressLook {
    /// Lies over the element.
    pub color: Hsla,
    /// Whether it grows from the finger over the whole rectangle, or fills the element's shape at once.
    pub grows: bool,
}

/// What it does when a finger rests on it.
pub(crate) type LongPressListener = Rc<dyn Fn(&LongPressEvent, &mut Window, &mut App)>;

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct PressState {
    is_down: bool,
    // From the element's corner.
    at: Point<Pixels>,
    began: Duration,
    since: Duration,
    lasts: Duration,
    from: f32,
    to: f32,
}

impl PressState {
    fn value(&self, now: Duration) -> f32 {
        if now <= self.since {
            return self.from;
        }
        let share = ((now - self.since).as_secs_f32() / self.lasts.as_secs_f32().max(0.001)).min(1.0);
        self.from + (self.to - self.from) * share
    }

    fn is_seen(&self, now: Duration) -> bool {
        self.to > 0.0 || (self.from > 0.0 && now < self.since + self.lasts)
    }
}

pub(crate) fn listen_for_press(state: &Rc<Cell<PressState>>, hitbox: &Hitbox, window: &mut Window) {
    let (state, hitbox, view) = (state.clone(), hitbox.clone(), window.current_view());
    window.on_mouse_event(move |event: &PressEvent, phase, window, cx| {
        if phase != DispatchPhase::Bubble {
            return;
        }
        let now = cx.animation_clock();
        let mut press = state.get();
        match event.phase {
            TouchPhase::Started if hitbox.is_hovered(window) => {
                cx.stop_propagation();
                let since = now + WAIT;
                let at = event.position - hitbox.origin;
                press = PressState { is_down: true, at, began: since, since, lasts: APPEAR, from: 0.0, to: 1.0 };
            }
            TouchPhase::Ended if press.is_down => {
                // A short tap is seen as well.
                press = PressState {
                    is_down: false,
                    began: press.began.min(now),
                    since: now,
                    lasts: LEAVE,
                    from: 1.0,
                    to: 0.0,
                    ..press
                };
            }
            TouchPhase::Cancelled if press.is_down => {
                let from = press.value(now);
                press = PressState { is_down: false, since: now, lasts: APPEAR, from, to: 0.0, ..press };
            }
            _ => return,
        }
        state.set(press);
        cx.notify(view);
    });
}

pub(crate) fn paint_press(
    press: PressState,
    look: PressLook,
    bounds: Bounds<Pixels>,
    corner_radii: Corners<Pixels>,
    window: &mut Window,
    cx: &App,
) {
    let now = cx.animation_clock();
    if !press.is_seen(now) {
        return;
    }
    if cx.reduce_motion() {
        if press.is_down {
            window.paint_quad(fill(bounds, look.color).corner_radii(corner_radii));
        }
        return;
    }
    let growth = look.grows.then(|| {
        let center = bounds.origin + press.at;
        let far = |at: Pixels, first: Pixels, last: Pixels| f32::from((at - first).max(last - at));
        let side = far(center.x, bounds.left(), bounds.right());
        let height = far(center.y, bounds.top(), bounds.bottom());
        let whole = Pixels::from(side.hypot(height));
        Growth { center, from: whole * SMALLEST, to: whole, since: press.began, lasts: GROW }
    });
    let change =
        Change { since: press.since, lasts: press.lasts, opacity: (press.from, press.to), growth, ..Change::default() };
    window.with_content_mask(Some(ContentMask { bounds }), |window| {
        window.with_change(change, |window| {
            window.paint_quad(fill(bounds, look.color).corner_radii(corner_radii));
        });
    });
}

pub(crate) fn listen_for_long_press(listener: LongPressListener, hitbox: &Hitbox, window: &mut Window) {
    let hitbox = hitbox.clone();
    window.on_mouse_event(move |event: &LongPressEvent, phase, window, cx| {
        if phase == DispatchPhase::Bubble && event.phase == TouchPhase::Started && hitbox.is_hovered(window) {
            window.prevent_default();
            cx.stop_propagation();
            listener(event, window, cx);
        }
    });
}
