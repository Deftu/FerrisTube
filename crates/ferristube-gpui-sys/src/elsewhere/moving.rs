use std::cell::Cell;

use gpui::{InteractiveElement, MouseButton};

use crate::double_click;

thread_local! {
    // Whether the mouse was pressed on such a part and hasn't moved since. Everything about windows is on one thread.
    static IS_PRESSED: Cell<bool> = const { Cell::new(false) };
}

// A part of a window that moves it, and that a double click does with what the system does for a title bar. It only
// starts with a movement: the system takes the mouse over then, and a click would never end.
pub trait MovesWindow: InteractiveElement + Sized {
    fn moves_window(self) -> Self {
        self.on_mouse_down(MouseButton::Left, |event, window, _| {
            IS_PRESSED.set(event.click_count == 1);
            if event.click_count == 2 {
                double_click(window);
            }
        })
        .on_mouse_up(MouseButton::Left, |_, _, _| IS_PRESSED.set(false))
        .on_mouse_move(|event, window, _| {
            if event.dragging() && IS_PRESSED.take() {
                window.start_window_move();
            }
        })
    }
}

impl<E: InteractiveElement> MovesWindow for E {}
