use std::cell::RefCell;
use std::panic::Location;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Bounds, CursorStyle, DispatchPhase, Div, ElementId, GlobalElementId, Hitbox, HitboxBehavior,
    InspectorElementId, LayoutId, MouseButton, MouseDownEvent, MouseExitEvent, MouseMoveEvent, MouseUpEvent, PaintQuad,
    Pixels, Point, Position, Rgba, Style, Window, div, fill, point, px, size,
};

use crate::autoscroll::{Extent, Scroller};
use crate::theme::Theme;

const WIDTH: f32 = 16.0;
const INSET: f32 = 4.0;
const MIN_THUMB: f32 = 56.0;
const RESTING_OPACITY: f32 = 0.6;

// Goes last in the `relative` box around whatever scrolls, along the edge where lines end.
pub fn scrollbar(scroller: &Scroller) -> AnyElement {
    Scrollbar { scroller: scroller.clone() }.into_any_element()
}

// The same for a whole page. Pages that start on the right have it on the right too, past the guide, where only the
// window can put it.
pub fn page_scrollbar(scroller: &Scroller, cx: &App) -> Option<AnyElement> {
    (!cx.direction().is_rtl()).then(|| scrollbar(scroller))
}

pub fn window_scrollbar(scroller: Option<Scroller>, cx: &App) -> Option<Div> {
    let scroller = scroller.filter(|_| cx.direction().is_rtl())?;
    let edge = div().absolute().top_0().bottom_0().left_0().w(px(WIDTH));
    Some(edge.child(scrollbar(&scroller)))
}

struct Scrollbar {
    scroller: Scroller,
}

#[derive(Default)]
struct State {
    is_hovered: bool,
    drag: Option<Drag>,
}

struct Drag {
    scroller: Scroller,
    // How far below the top of the thumb it is held.
    grip: Pixels,
    pointer: Pixels,
}

#[derive(Clone, Copy)]
struct Track {
    bounds: Bounds<Pixels>,
    extent: Extent,
    thumb: Pixels,
}

impl Track {
    fn new(bounds: Bounds<Pixels>, extent: Extent) -> Self {
        let share = extent.viewport / (extent.viewport + extent.max);
        let thumb = (bounds.size.height * share).max(px(MIN_THUMB)).min(bounds.size.height);
        Self { bounds, extent, thumb }
    }

    fn room(&self) -> Pixels {
        self.bounds.size.height - self.thumb
    }

    fn thumb_top(&self, drag: Option<&Drag>) -> Pixels {
        // The thumb stays under the mouse, also when the page turns out longer than it was thought to be.
        let top = match drag {
            Some(drag) => drag.pointer - drag.grip - self.bounds.top(),
            None => self.room() * (self.extent.position / self.extent.max),
        };
        self.bounds.top() + top.clamp(px(0.0), self.room())
    }

    fn position(&self, drag: &Drag) -> Pixels {
        let room = self.room();
        if room <= px(0.0) {
            return self.extent.position;
        }
        self.extent.max * ((self.thumb_top(Some(drag)) - self.bounds.top()) / room)
    }

    fn is_on_thumb(&self, y: Pixels) -> bool {
        let top = self.thumb_top(None);
        (top..top + self.thumb).contains(&y)
    }
}

impl Drag {
    fn start(scroller: Scroller, grip: Pixels, pointer: Pixels) -> Self {
        scroller.set_dragged(true);
        Self { scroller, grip, pointer }
    }
}

impl Drop for Drag {
    fn drop(&mut self) {
        self.scroller.set_dragged(false);
    }
}

impl Element for Scrollbar {
    type RequestLayoutState = ();
    type PrepaintState = Option<(Track, Hitbox, Rc<RefCell<State>>)>;

    fn id(&self) -> Option<ElementId> {
        Some("scrollbar".into())
    }

    fn source_location(&self) -> Option<&'static Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style { position: Position::Absolute, ..Style::default() };
        style.inset.top = px(0.0).into();
        style.inset.right = px(0.0).into();
        style.inset.bottom = px(0.0).into();
        style.size.width = px(WIDTH).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        (): &mut (),
        window: &mut Window,
        _: &mut App,
    ) -> Self::PrepaintState {
        let extent = self.scroller.extent();
        let id = id.filter(|_| extent.max >= px(1.0) && extent.viewport > px(0.0))?;
        let state = window.with_element_state(id, |state: Option<Rc<RefCell<State>>>, _| {
            let state = state.unwrap_or_default();
            (state.clone(), state)
        });
        // Nothing the mouse passes on the way reacts to it during a drag.
        let reach = match state.borrow().drag {
            Some(_) => Bounds::new(Point::default(), window.viewport_size()),
            None => bounds,
        };
        let hitbox = window
            .with_selectable_text(false, |window| window.insert_hitbox(reach, HitboxBehavior::BlockMouseExceptScroll));
        Some((Track::new(bounds, extent), hitbox, state))
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        (): &mut (),
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let Some((track, hitbox, state)) = prepaint.take() else { return };
        window.set_cursor_style(CursorStyle::Arrow, &hitbox);
        window.paint_quad(thumb(&track, &state.borrow(), cx.global::<Theme>().text_secondary));
        listen(&self.scroller, track, &hitbox, &state, window);
    }
}

fn thumb(track: &Track, state: &State, colour: Rgba) -> PaintQuad {
    let is_active = state.is_hovered || state.drag.is_some();
    let colour = if is_active { colour } else { colour.opacity(RESTING_OPACITY) };
    let origin = point(track.bounds.left() + px(INSET), track.thumb_top(state.drag.as_ref()) + px(INSET));
    let size = size(px(WIDTH - 2.0 * INSET), track.thumb - px(2.0 * INSET));
    fill(Bounds::new(origin, size), colour).corner_radii(px(WIDTH / 2.0 - INSET))
}

fn listen(scroller: &Scroller, track: Track, hitbox: &Hitbox, state: &Rc<RefCell<State>>, window: &mut Window) {
    let view = window.current_view();
    window.on_mouse_event({
        let (scroller, hitbox, state) = (scroller.clone(), hitbox.clone(), state.clone());
        move |event: &MouseDownEvent, phase, window, cx| {
            if phase != DispatchPhase::Bubble || event.button != MouseButton::Left || !hitbox.is_hovered(window) {
                return;
            }
            cx.stop_propagation();
            let pointer = event.position.y;
            if track.is_on_thumb(pointer) {
                let grip = pointer - track.thumb_top(None);
                state.borrow_mut().drag = Some(Drag::start(scroller.clone(), grip, pointer));
                cx.notify(view);
            } else {
                scroller.glide_by_page(pointer > track.thumb_top(None), window, cx);
            }
        }
    });
    window.on_mouse_event({
        let (hitbox, state) = (hitbox.clone(), state.clone());
        // Before anything else, because a drag goes on outside the bar.
        move |event: &MouseMoveEvent, phase, window, cx| {
            if phase != DispatchPhase::Capture {
                return;
            }
            let mut state = state.borrow_mut();
            if event.pressed_button != Some(MouseButton::Left) && state.drag.take().is_some() {
                cx.notify(view);
            }
            if let Some(drag) = &mut state.drag {
                drag.pointer = event.position.y;
                drag.scroller.jump_to(track.position(drag));
                cx.stop_propagation();
                cx.notify(view);
                return;
            }
            let is_hovered = hitbox.is_hovered(window) && track.is_on_thumb(event.position.y);
            if state.is_hovered != is_hovered {
                state.is_hovered = is_hovered;
                cx.notify(view);
            }
        }
    });
    window.on_mouse_event({
        let state = state.clone();
        move |event: &MouseUpEvent, phase, _, cx| {
            let mut state = state.borrow_mut();
            if phase == DispatchPhase::Capture && event.button == MouseButton::Left && state.drag.take().is_some() {
                state.is_hovered = track.bounds.contains(&event.position);
                cx.stop_propagation();
                cx.notify(view);
            }
        }
    });
    let state = state.clone();
    window.on_mouse_event(move |_: &MouseExitEvent, _, _, cx| {
        let mut state = state.borrow_mut();
        if state.is_hovered && state.drag.is_none() {
            state.is_hovered = false;
            cx.notify(view);
        }
    });
}
