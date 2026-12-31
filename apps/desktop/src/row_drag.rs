use std::cell::Cell;
use std::rc::Rc;

pub use ferristube_ui::RowDrag;
use gpui::prelude::*;
use gpui::{
    Bounds, Context, CursorStyle, DispatchPhase, HitboxBehavior, MouseButton, MouseMoveEvent, MouseUpEvent, Pixels,
    Point, WeakEntity, canvas,
};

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
