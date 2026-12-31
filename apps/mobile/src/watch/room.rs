use gpui::prelude::*;
use gpui::{
    Context, DispatchPhase, HitboxBehavior, ListOffset, Move, Pixels, ScrollEvent, TouchPhase, Unread, canvas, div,
    moved, point, px, unread,
};

use super::Watch;

// An upright video reaches further down than the place where the page begins. The first line of the list has room for that
// at its top, so that scrolling alone brings the page up while the video gives way.
impl Watch {
    pub fn make_room(&mut self, room: Pixels, cx: &mut Context<Self>) {
        if self.room == room {
            return;
        }
        let top = self.list.logical_scroll_top();
        // What is being read stays where it is.
        if top.item_ix == 0 && top.offset_in_item > px(0.0) {
            let offset_in_item = (top.offset_in_item + room - self.room).max(px(0.0));
            self.list.scroll_to(ListOffset { item_ix: 0, offset_in_item });
        }
        self.room = room;
        self.list.remeasure_items(0..1);
        cx.notify();
    }

    // As much of it as isn't scrolled away.
    pub fn room_left(&self) -> Pixels {
        let top = self.list.logical_scroll_top();
        if top.item_ix > 0 { px(0.0) } else { (self.room - top.offset_in_item).clamp(px(0.0), self.room) }
    }

    // A scroll belongs to whatever lies where its finger came down. On the way back, the video grows over that place, and
    // the page would stop there.
    pub(super) fn keep_scrolling(&self) -> Option<impl IntoElement + use<>> {
        let (list, is_scrolled) = (self.list.clone(), self.is_scrolled.clone());
        let area = canvas(
            |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |_, hitbox, window, _| {
                window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
                    if phase != DispatchPhase::Capture {
                        return;
                    }
                    let is_here = hitbox.is_hovered(window);
                    if event.touch_phase == TouchPhase::Started {
                        is_scrolled.set(is_here);
                    }
                    if is_scrolled.get() && !is_here {
                        cx.stop_propagation();
                        list.scroll_by_event(event, window, cx);
                    }
                });
            },
        );
        (self.room > px(0.0)).then(|| area.absolute().size_full())
    }

    // The page goes up with the video that makes room for a panel.
    pub(super) fn under_panel(&self, page: impl IntoElement) -> Unread {
        let shift = point(px(0.0), -(self.room_left() * self.covered()));
        let page = moved(div().absolute().size_full().child(page), Move { shift, ..Move::default() });
        unread(page, self.has_panel())
    }
}
