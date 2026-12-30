use std::cell::RefCell;
use std::rc::Rc;

use gpui::{App, FocusHandle, Pixels, ScrollHandle, Window, point, px};

// Between what has the focus and the edge of the view.
const ROOM: Pixels = px(12.0);
const SLACK: Pixels = px(1.0);

// Scrolls to what Tab has just reached.
#[derive(Clone, Default)]
pub struct FocusScroll {
    last: Rc<RefCell<Option<FocusHandle>>>,
}

impl FocusScroll {
    // Belongs in every render of what scrolls.
    pub fn follow(&self, handle: &ScrollHandle, window: &Window, cx: &App) {
        let focus = window.focused(cx);
        if *self.last.borrow() == focus {
            return;
        }
        let is_wanted = focus.is_some() && window.last_input_was_keyboard();
        self.last.replace(focus);
        if is_wanted {
            let handle = handle.clone();
            // This frame is the first to know where it is.
            window.on_next_frame(move |window, cx| reveal(&handle, window, cx));
        }
    }
}

fn reveal(handle: &ScrollHandle, window: &mut Window, cx: &App) {
    let Some((area, clip)) = window.focused_area() else { return };
    let (view, most) = (handle.bounds(), handle.max_offset());
    // Menus and bars around the view aren't clipped to it, and don't scroll with it.
    let is_rtl = cx.direction().is_rtl();
    let is_past_start = if is_rtl { clip.right() > view.right() + SLACK } else { clip.left() < view.left() - SLACK };
    if is_past_start || clip.top() < view.top() - SLACK {
        return;
    }
    let x = match is_rtl {
        _ if most.x <= px(0.0) => px(0.0),
        true => missing(view.right() - area.right(), view.right() - area.left(), px(0.0), view.size.width),
        false => missing(area.left(), area.right(), view.left(), view.right()),
    };
    let y = if most.y > px(0.0) { missing(area.top(), area.bottom(), view.top(), view.bottom()) } else { px(0.0) };
    if x != px(0.0) || y != px(0.0) {
        let offset = handle.offset();
        handle.set_offset(point((offset.x + x).clamp(-most.x, px(0.0)), (offset.y + y).clamp(-most.y, px(0.0))));
        window.refresh();
    }
}

// How far to move it, with its start in view if it doesn't fit.
fn missing(start: Pixels, end: Pixels, view_start: Pixels, view_end: Pixels) -> Pixels {
    if start < view_start || end - start > view_end - view_start {
        view_start + ROOM - start
    } else if end > view_end {
        view_end - ROOM - end
    } else {
        px(0.0)
    }
}
