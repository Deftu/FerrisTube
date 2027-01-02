use gpui::prelude::*;
use gpui::{App, DispatchPhase, ListOffset, MouseDownEvent, Pixels, ScrollEvent, Window, canvas, point, px};

use crate::autoscroll::Scroller;

const SLACK: Pixels = px(1.0);

// How far down a page somebody was, to go back there once it has loaded again.
#[derive(Clone, Copy)]
pub enum ScrollPlace {
    Page(Pixels),
    // A list doesn't know the height of what it never drew, so pixels would lead somewhere else.
    List(ListOffset),
}

impl ScrollPlace {
    // Nothing at the top, where every page starts.
    pub fn of(scroller: &Scroller) -> Option<Self> {
        match scroller {
            Scroller::Page(handle) => {
                let position = -handle.offset().y;
                (position > SLACK).then_some(Self::Page(position))
            }
            Scroller::List(list) => {
                let top = list.logical_scroll_top();
                (top.item_ix > 0 || top.offset_in_item > SLACK).then_some(Self::List(top))
            }
        }
    }

    pub fn go_to_top(scroller: &Scroller) {
        match scroller {
            Scroller::Page(handle) => handle.set_offset(point(handle.offset().x, px(0.0))),
            Scroller::List(list) => list.scroll_to(ListOffset::default()),
        }
    }

    // Goes there, or as far down as the page reaches by now, where it loads more. Belongs before the page is drawn, and
    // returns whether it has arrived.
    pub fn restore(self, scroller: &Scroller) -> bool {
        match (self, scroller) {
            (Self::Page(position), Scroller::Page(handle)) => {
                let offset = handle.offset();
                if (offset.y + position).abs() <= SLACK {
                    return true;
                }
                handle.set_offset(point(offset.x, -position));
                false
            }
            (Self::List(top), Scroller::List(list)) => {
                let is_there = top.item_ix < list.item_count();
                if is_there {
                    list.scroll_to(top)
                } else {
                    list.scroll_to_end()
                }
                is_there
            }
            _ => true,
        }
    }
}

// Tells when somebody goes somewhere by themselves, whatever the mouse is over.
pub fn watch_mouse(on_use: impl Fn(&mut App) + Clone + 'static) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |_, (), window: &mut Window, _| {
            let on_press = on_use.clone();
            window.on_mouse_event(move |_: &ScrollEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture {
                    on_use(cx);
                }
            });
            window.on_mouse_event(move |_: &MouseDownEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture {
                    on_press(cx);
                }
            });
        },
    )
    .absolute()
    .size_0()
}
