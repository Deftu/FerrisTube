use std::cell::Cell;

use gpui::{InteractiveElement, MouseButton, Pixels, Point, Window};
use gpui_platform_linux::{TitleClick, title_click};

thread_local! {
    // Whether the mouse was pressed on such a part and hasn't moved since. Everything about windows is on one thread.
    static IS_PRESSED: Cell<bool> = const { Cell::new(false) };
}

// A part of a window that moves it, and that clicks do with what the desktop does for a title bar. It only starts with
// a movement: the desktop takes the mouse over then, and a click would never end.
pub trait MovesWindow: InteractiveElement + Sized {
    fn moves_window(self) -> Self {
        self.on_mouse_down(MouseButton::Left, |event, window, _| {
            IS_PRESSED.set(event.click_count == 1);
            if event.click_count == 2 {
                click(MouseButton::Left, event.position, window);
            }
        })
        .on_mouse_up(MouseButton::Left, |_, _, _| IS_PRESSED.set(false))
        .on_mouse_down(MouseButton::Middle, |event, window, _| click(MouseButton::Middle, event.position, window))
        .on_mouse_down(MouseButton::Right, |event, window, _| click(MouseButton::Right, event.position, window))
        .on_mouse_move(|event, window, _| {
            if event.dragging() && IS_PRESSED.take() {
                window.start_window_move();
            }
        })
    }
}

impl<E: InteractiveElement> MovesWindow for E {}

pub fn double_click(window: &Window) {
    click(MouseButton::Left, window.mouse_position(), window);
}

fn click(button: MouseButton, place: Point<Pixels>, window: &Window) {
    match title_click(button) {
        TitleClick::Maximize => window.zoom_window(),
        TitleClick::Minimize => window.minimize_window(),
        TitleClick::Menu => window.show_window_menu(place),
        TitleClick::Nothing => {}
    }
}
