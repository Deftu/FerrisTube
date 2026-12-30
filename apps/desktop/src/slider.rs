use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    App, Bounds, DispatchPhase, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Styled,
    Window, canvas,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Slide {
    Hover(f32),
    Leave,
    Start(f32),
    Move(f32),
    End(f32),
}

// An invisible layer that turns mouse input into fractions of its width. A drag goes on
// outside it, so it listens to the whole window.
pub fn slide_area(
    is_dragging: bool,
    is_hovered: bool,
    on_slide: impl Fn(Slide, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let on_slide = Rc::new(on_slide);
    // The button can be released before the next frame, which would tell about the drag.
    let is_pressed = Rc::new(Cell::new(is_dragging));
    canvas(
        |bounds, window, _| window.insert_hitbox(bounds, gpui::HitboxBehavior::Normal),
        move |bounds, hitbox, window, _| {
            let is_rtl = window.is_rtl();
            let fraction = move |x| fraction(bounds, x, is_rtl);
            window.on_mouse_event({
                let (on_slide, hitbox, is_pressed) = (on_slide.clone(), hitbox.clone(), is_pressed.clone());
                move |event: &MouseDownEvent, phase, window, cx| {
                    if phase == DispatchPhase::Bubble && event.button == MouseButton::Left && hitbox.is_hovered(window)
                    {
                        is_pressed.set(true);
                        on_slide(Slide::Start(fraction(event.position.x)), window, cx);
                        cx.stop_propagation();
                    }
                }
            });
            window.on_mouse_event({
                let on_slide = on_slide.clone();
                move |event: &MouseMoveEvent, phase, window, cx| {
                    if phase != DispatchPhase::Capture {
                        return;
                    }
                    let at = fraction(event.position.x);
                    if is_dragging {
                        on_slide(Slide::Move(at), window, cx);
                    } else if hitbox.is_hovered(window) {
                        on_slide(Slide::Hover(at), window, cx);
                    } else if is_hovered {
                        on_slide(Slide::Leave, window, cx);
                    }
                }
            });
            window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture && event.button == MouseButton::Left && is_pressed.take() {
                    on_slide(Slide::End(fraction(event.position.x)), window, cx);
                    cx.stop_propagation();
                }
            });
        },
    )
    .absolute()
    .inset_0()
}

fn fraction(bounds: Bounds<Pixels>, x: Pixels, is_rtl: bool) -> f32 {
    let distance = if is_rtl { bounds.right() - x } else { x - bounds.left() };
    (distance / bounds.size.width).clamp(0.0, 1.0)
}
