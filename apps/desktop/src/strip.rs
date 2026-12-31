use std::cell::Cell;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{App, Div, ElementId, ScrollHandle, Stateful, Window, div, point, px};

use crate::card_margin::NEAR_MARGIN;
use crate::focus_scroll::FocusScroll;
use crate::icons::Icon;
use crate::theme::Theme;

pub const ARROW: f32 = 40.0;
// How far an arrow reaches past the line. A page's scrollbar begins right there.
const REACH: f32 = 8.0;

// One line of things that slides sideways, with an arrow at each end that has more.
#[derive(Clone, Default)]
pub struct Strip {
    handle: ScrollHandle,
    // The width it had last time, because the handle only knows the previous frame's.
    room: Rc<Cell<f32>>,
    focus: FocusScroll,
}

impl Strip {
    // `step` is how far an arrow goes, `arrow_top` where it sits.
    pub fn view(
        &self,
        id: impl Into<ElementId>,
        line: Div,
        size: [f32; 3],
        window: &Window,
        cx: &App,
    ) -> Stateful<Div> {
        self.view_cards(id, line, size, NEAR_MARGIN, window, cx)
    }

    // For cards with a hover background that reaches `margin` past them.
    pub fn view_cards(
        &self,
        id: impl Into<ElementId>,
        line: Div,
        size: [f32; 3],
        margin: f32,
        window: &Window,
        cx: &App,
    ) -> Stateful<Div> {
        self.focus.follow(&self.handle, window, cx);
        self.view_in(id, line, size, margin, window, cx.global::<Theme>())
    }

    // With arrows in other colours than the app's.
    pub fn view_in(
        &self,
        id: impl Into<ElementId>,
        line: Div,
        [room, step, arrow_top]: [f32; 3],
        margin: f32,
        window: &Window,
        theme: &Theme,
    ) -> Stateful<Div> {
        if (self.room.replace(room) - room).abs() > 0.5 {
            window.request_animation_frame();
        }
        let offset = -f32::from(self.handle.offset().x);
        let end = f32::from(self.handle.max_offset().x);
        div()
            .id(id)
            .relative()
            .flex()
            .flex_col()
            .w(px(room))
            .child(
                div()
                    .id("line")
                    .m(px(-margin))
                    .p(px(margin))
                    .flex()
                    .overflow_x_scroll()
                    .restrict_scroll_to_axis()
                    .track_scroll(&self.handle)
                    .child(line.flex().flex_none()),
            )
            .when(offset > 1.0, |strip| {
                strip.child(self.arrow("back", -step, theme).left(px(-REACH)).top(px(arrow_top)))
            })
            .when(offset + 1.0 < end, |strip| {
                strip.child(self.arrow("forward", step, theme).right(px(-REACH)).top(px(arrow_top)))
            })
    }

    // Goes there if that part of the line isn't in view.
    pub fn reveal(&self, start: f32, end: f32) {
        let (offset, room) = (self.handle.offset(), self.room.get());
        let now = -f32::from(offset.x);
        let next = if start < now { start } else { now.max(end - room) };
        self.handle.set_offset(point(px(-next), offset.y));
    }

    pub fn reset(&self) {
        self.handle.set_offset(point(px(0.0), px(0.0)));
    }

    fn arrow(&self, id: &'static str, distance: f32, theme: &Theme) -> Stateful<Div> {
        let (handle, hover) = (self.handle.clone(), theme.outline);
        let icon = if distance < 0.0 { Icon::Back } else { Icon::Forward };
        div()
            .id(id)
            .absolute()
            .flex()
            .items_center()
            .justify_center()
            .size(px(ARROW))
            .rounded_full()
            .occlude()
            .cursor_pointer()
            .bg(theme.menu)
            .border_1()
            .border_color(theme.outline)
            .shadow_md()
            .hover(move |style| style.bg(hover))
            .child(icon.view(24.0, theme.text))
            .on_click(move |_, window, cx| {
                cx.stop_propagation();
                handle.glide_by(point(px(distance), px(0.0)), window, cx);
            })
    }
}
