use std::mem::replace;

use gpui::{App, Context, FocusHandle, KeyDownEvent, Window};

// More than any dialog has.
const MAX_STOPS: usize = 500;

// Keeps the keys in something that lies over the page. It needs `track_focus` and `tab_group` with this `focus`.
pub struct FocusScope {
    pub focus: FocusHandle,
    // What had the focus before.
    back: Option<FocusHandle>,
    shown: Option<usize>,
}

impl FocusScope {
    pub fn new(cx: &App) -> Self {
        Self { focus: cx.focus_handle(), back: None, shown: None }
    }

    // Belongs in every render. `shown` is nothing while it's closed, and another number when what is in it changes.
    pub fn follow<T>(&mut self, shown: Option<usize>, window: &mut Window, cx: &mut Context<T>) {
        let before = replace(&mut self.shown, shown);
        if before == shown {
            return;
        }
        let next = if shown.is_some() {
            if before.is_none() {
                self.back = window.focused(cx);
            }
            Some(self.focus.clone())
        } else {
            let is_inside = self.focus.contains_focused(window, cx);
            self.back.take().filter(|_| is_inside)
        };
        if let Some(next) = next {
            window.defer(cx, move |window, cx| window.focus(&next, cx));
        }
    }

    // Returns whether the key was Tab.
    pub fn on_key(&self, event: &KeyDownEvent, window: &mut Window, cx: &mut App) -> bool {
        let is_tab = event.keystroke.key == "tab";
        if is_tab {
            self.step(event.keystroke.modifiers.shift, window, cx);
            cx.stop_propagation();
        }
        is_tab
    }

    // To the next or the last control, and from the end to the start.
    pub fn step(&self, is_back: bool, window: &mut Window, cx: &mut App) {
        if !is_back {
            window.focus_next(cx);
            if !self.is_on_a_stop(window, cx) {
                window.focus(&self.focus, cx);
                window.focus_next(cx);
            }
            return;
        }
        let is_at_start = self.focus.is_focused(window);
        window.focus_prev(cx);
        if is_at_start || !self.is_on_a_stop(window, cx) {
            window.focus(&self.focus, cx);
            let mut last = None;
            for _ in 0..MAX_STOPS {
                window.focus_next(cx);
                if !self.is_on_a_stop(window, cx) {
                    break;
                }
                let now = window.focused(cx);
                if last == now {
                    break;
                }
                last = now;
            }
            if let Some(last) = last {
                window.focus(&last, cx);
            }
        }
    }

    fn is_on_a_stop(&self, window: &Window, cx: &App) -> bool {
        self.focus.contains_focused(window, cx) && !self.focus.is_focused(window)
    }
}
