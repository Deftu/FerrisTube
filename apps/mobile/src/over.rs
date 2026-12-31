use std::cell::Cell;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{App, DispatchPhase, HitboxBehavior, Pixels, ScrollEvent, TouchPhase, Window, canvas, px};

// What a finger does that pulls a list down which is at its top already. The list doesn't hear of it.
#[derive(Clone, Copy, Debug)]
pub enum Pulled {
    // How far, from where the list was at its top.
    Move(Pixels),
    // The speed is in pixels per second.
    End { speed: f32 },
}

// Lives as long as the view, as `Finger` does.
#[derive(Clone, Default)]
pub struct Over(Rc<Cell<State>>);

#[derive(Clone, Copy, Default)]
struct State {
    has_finger: bool,
    way: Pixels,
}

impl Over {
    // Covers its parent, and has to lie above the list.
    pub fn area<T: Fn(&App) -> bool + 'static, F: Fn(Pulled, &mut Window, &mut App) + 'static>(
        &self,
        is_at_top: T,
        listener: F,
    ) -> impl IntoElement + use<T, F> {
        let (state, held) = (self.0.clone(), self.0.clone());
        let paint = move |event: &ScrollEvent, window: &mut Window, cx: &mut App| {
            let mut now = state.get();
            if event.touch_phase == TouchPhase::Started {
                now = State { has_finger: true, ..State::default() };
            }
            // What goes on after the finger has left is a throw.
            if !now.has_finger {
                return;
            }
            let by = event.delta.pixel_delta(px(20.0)).y;
            let was_pulled = now.way > px(0.0);
            if event.touch_phase == TouchPhase::Ended || event.touch_phase == TouchPhase::Cancelled {
                state.set(State::default());
                if was_pulled {
                    cx.stop_propagation();
                    let is_thrown = event.touch_phase == TouchPhase::Ended;
                    let speed = if is_thrown { window.fling_velocity().y } else { 0.0 };
                    listener(Pulled::End { speed }, window, cx);
                }
                return;
            }
            if was_pulled || (by > px(0.0) && is_at_top(cx)) {
                now.way = (now.way + by).max(px(0.0));
                cx.stop_propagation();
                listener(Pulled::Move(now.way), window, cx);
            }
            state.set(now);
        };
        let paint = Rc::new(paint);
        canvas(
            |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |_, hitbox, window, _| {
                window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
                    // A list that is pulled moves away from where the finger landed.
                    let is_pulled = held.get().way > px(0.0);
                    if phase == DispatchPhase::Capture && (is_pulled || hitbox.id.should_handle_scroll(window)) {
                        paint(event, window, cx);
                    }
                });
            },
        )
        .absolute()
        .inset_0()
    }
}
