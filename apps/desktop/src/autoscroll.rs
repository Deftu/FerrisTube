use std::time::Instant;

use gpui::prelude::*;
use gpui::{
    App, Bounds, CursorStyle, Direction, Div, Keystroke, ListState, Pixels, Point, ScrollHandle, Window, div, point, px,
};

use crate::icons::Icon;
use crate::theme::Theme;

// Chrome's own numbers, with the speed in pixels per millisecond.
const DEAD_ZONE: f32 = 15.0;
const EXPONENT: f32 = 2.2;
const SPEED: f32 = 0.000_008;
const MARKER: f32 = 28.0;
const PAGE_SHARE: f32 = 0.875;
const ARROW_KEY_STEP: f32 = 40.0;

#[derive(Clone)]
pub enum Scroller {
    Page(ScrollHandle),
    List(ListState),
}

#[derive(Clone, Copy)]
pub struct Extent {
    pub position: Pixels,
    pub max: Pixels,
    pub viewport: Pixels,
}

impl Scroller {
    pub fn extent(&self) -> Extent {
        let (position, max, viewport) = match self {
            Self::Page(handle) => (handle.offset(), handle.max_offset(), handle.bounds()),
            Self::List(list) => {
                (list.scroll_px_offset_for_scrollbar(), list.max_offset_for_scrollbar(), list.viewport_bounds())
            }
        };
        Extent { position: -position.y, max: max.y, viewport: viewport.size.height }
    }

    pub fn jump_to(&self, position: Pixels) {
        match self {
            Self::Page(handle) => handle.set_offset(point(handle.offset().x, -position)),
            Self::List(list) => list.set_offset_from_scrollbar(point(px(0.0), -position)),
        }
    }

    pub fn glide_by(&self, distance: Pixels, window: &mut Window, cx: &mut App) {
        match self {
            Self::Page(handle) => handle.glide_by(point(px(0.0), distance), window, cx),
            Self::List(list) => list.glide_by(distance, window, cx),
        }
    }

    pub fn glide_by_page(&self, is_down: bool, window: &mut Window, cx: &mut App) {
        let distance = self.extent().viewport * PAGE_SHARE;
        self.glide_by(if is_down { distance } else { -distance }, window, cx);
    }

    // Returns false for keys that don't scroll.
    pub fn scroll_by_key(&self, keystroke: &Keystroke, window: &mut Window, cx: &mut App) -> bool {
        let modifiers = keystroke.modifiers;
        if modifiers.control || modifiers.alt || modifiers.platform {
            return false;
        }
        let extent = self.extent();
        match keystroke.key.as_str() {
            "pageup" => self.glide_by_page(false, window, cx),
            "pagedown" => self.glide_by_page(true, window, cx),
            "space" => self.glide_by_page(!modifiers.shift, window, cx),
            "up" => self.glide_by(px(-ARROW_KEY_STEP), window, cx),
            "down" => self.glide_by(px(ARROW_KEY_STEP), window, cx),
            "home" => self.glide_by(-extent.position, window, cx),
            "end" => self.glide_by(extent.max - extent.position, window, cx),
            _ => return false,
        }
        true
    }

    // A list measures more of itself on the way, which would move the end while someone drags to it.
    pub fn set_dragged(&self, is_dragged: bool) {
        match self {
            Self::List(list) if is_dragged => list.scrollbar_drag_started(),
            Self::List(list) => list.scrollbar_drag_ended(),
            Self::Page(_) => {}
        }
    }

    // Where it is in the window.
    pub fn viewport(&self) -> Bounds<Pixels> {
        match self {
            Self::Page(handle) => handle.bounds(),
            Self::List(list) => list.viewport_bounds(),
        }
    }

    pub fn scroll_by(&self, distance: Pixels) {
        match self {
            Self::Page(handle) => {
                let offset = handle.offset();
                let y = (offset.y - distance).clamp(-handle.max_offset().y, px(0.0));
                handle.set_offset(point(offset.x, y));
            }
            Self::List(list) => list.scroll_by(distance),
        }
    }
}

pub struct Autoscroll {
    scroller: Scroller,
    origin: Point<Pixels>,
    last_step: Instant,
    has_left_origin: bool,
}

impl Autoscroll {
    pub fn start(scroller: Scroller, origin: Point<Pixels>) -> Option<Self> {
        (scroller.extent().max > px(0.0)).then(|| Self {
            scroller,
            origin,
            last_step: Instant::now(),
            has_left_origin: false,
        })
    }

    // Letting go of the button ends it after a drag, but not after a click.
    pub fn is_drag(&self) -> bool {
        self.has_left_origin
    }

    // Returns whether the page is moving.
    pub fn step(&mut self, mouse: Point<Pixels>) -> bool {
        let elapsed = self.last_step.elapsed().as_secs_f32() * 1000.0;
        self.last_step = Instant::now();
        let distance = f32::from(mouse.y - self.origin.y);
        if distance.abs() <= DEAD_ZONE {
            return false;
        }
        // The first step after a rest would count the whole rest.
        if self.has_left_origin {
            let speed = distance.abs().powf(EXPONENT) * SPEED * distance.signum();
            self.scroller.scroll_by(px(speed * elapsed.min(100.0)));
        }
        self.has_left_origin = true;
        true
    }

    pub fn view(&self, theme: &Theme) -> Div {
        div().absolute().inset_0().direction(Direction::LeftToRight).occlude().cursor(CursorStyle::ResizeUpDown).child(
            div()
                .absolute()
                .left(self.origin.x - px(MARKER / 2.0))
                .top(self.origin.y - px(MARKER / 2.0))
                .size(px(MARKER))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(theme.menu)
                .border_1()
                .border_color(theme.outline)
                .child(Icon::Autoscroll.view(20.0, theme.text)),
        )
    }
}
