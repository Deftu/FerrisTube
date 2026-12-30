use gpui::{InteractiveElement, WindowControlArea};

// A part of a window that moves it like a title bar. What occludes it doesn't.
pub trait MovesWindow: InteractiveElement + Sized {
    fn moves_window(self) -> Self {
        self.window_control_area(WindowControlArea::Drag)
    }
}

impl<E: InteractiveElement> MovesWindow for E {}
