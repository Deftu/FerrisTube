use std::cell::Cell;
use std::rc::Rc;
use std::time::Instant;

use gpui::prelude::*;
use gpui::{
    Bounds, Context, CursorStyle, DispatchPhase, HitboxBehavior, MouseButton, MouseMoveEvent, MouseUpEvent, Pixels,
    Point, WeakEntity, canvas,
};

// A press on the handle that moves less than this is only a click.
const SLACK: f32 = 3.0;
// This close to an edge of the list, a drag scrolls it.
const EDGE: f32 = 36.0;
// Pixels a second, at the very edge.
const EDGE_SPEED: f32 = 700.0;
const MAX_STEP: f32 = 0.05;

// A row on its way to another place in its list.
pub struct RowDrag {
    pub from: usize,
    pub to: usize,
    pub has_moved: bool,
    // How far below the top of the row it's held.
    grip: f32,
    start: Point<Pixels>,
    pointer: Point<Pixels>,
    last_step: Instant,
}

impl RowDrag {
    pub fn new(from: usize, grip: f32, pointer: Point<Pixels>) -> Self {
        Self { from, to: from, has_moved: false, grip, start: pointer, pointer, last_step: Instant::now() }
    }

    // Where the top of the row is in the window.
    pub fn top(&self) -> f32 {
        f32::from(self.pointer.y) - self.grip
    }

    // Returns whether it has left its place.
    pub fn pull(&mut self, pointer: Point<Pixels>) -> bool {
        self.pointer = pointer;
        self.has_moved |= f32::from((pointer.y - self.start.y).abs()) >= SLACK;
        self.has_moved
    }

    // How far the list has to scroll in this frame.
    pub fn scroll_step(&mut self, list: Bounds<Pixels>) -> f32 {
        let elapsed = self.last_step.elapsed().as_secs_f32().min(MAX_STEP);
        self.last_step = Instant::now();
        let above = f32::from(list.top() - self.pointer.y) + EDGE;
        let below = f32::from(self.pointer.y - list.bottom()) + EDGE;
        let push = if above > 0.0 { -above } else { below.max(0.0) };
        (push / EDGE).clamp(-1.0, 1.0) * EDGE_SPEED * elapsed
    }

    // Where a row lands while there's a gap for the dragged one.
    pub fn place_of(&self, index: usize) -> usize {
        let place = index - usize::from(index > self.from);
        place + usize::from(place >= self.to)
    }
}

pub struct DragWatch<T> {
    pub list: WeakEntity<T>,
    pub is_moving: bool,
    // The button can be released before the next frame, which would tell about the drag.
    pub is_pressed: Rc<Cell<bool>>,
    pub drag_to: fn(&mut T, Point<Pixels>, &mut Context<T>),
    pub drop: fn(&mut T, &mut Context<T>),
}

impl<T: 'static> DragWatch<T> {
    // Listens to the whole window, because a drag goes on outside the list.
    pub fn view(self) -> impl IntoElement {
        let Self { list, is_moving, is_pressed, drag_to, drop } = self;
        canvas(
            move |_, window, _| {
                is_moving.then(|| {
                    // Nothing on the page reacts to the mouse meanwhile.
                    let page = Bounds { origin: Point::default(), size: window.viewport_size() };
                    window.insert_hitbox(page, HitboxBehavior::BlockMouse)
                })
            },
            move |_, hitbox, window, _| {
                if let Some(hitbox) = &hitbox {
                    window.set_cursor_style(CursorStyle::ClosedHand, hitbox);
                }
                window.on_mouse_event({
                    let (list, is_pressed) = (list.clone(), is_pressed.clone());
                    move |event: &MouseMoveEvent, phase, _, cx| {
                        if phase != DispatchPhase::Capture || !is_pressed.get() {
                            return;
                        }
                        let is_held = event.pressed_button == Some(MouseButton::Left);
                        let _ =
                            list.update(
                                cx,
                                |list, cx| {
                                    if is_held { drag_to(list, event.position, cx) } else { drop(list, cx) }
                                },
                            );
                    }
                });
                window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture && event.button == MouseButton::Left && is_pressed.get() {
                        let _ = list.update(cx, drop);
                        cx.stop_propagation();
                    }
                });
            },
        )
        .absolute()
        .size_0()
    }
}
