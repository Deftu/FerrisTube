use std::cell::Cell;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    App, Bounds, CursorStyle, DispatchPhase, HitboxBehavior, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    Pixels, Point, Window, canvas, point, px, size,
};

use crate::settings::Settings;
use crate::watch_page::TOP_BAR;

const ASPECT: f32 = 16.0 / 9.0;
const MIN_WIDTH: f32 = 256.0;
// Around the player, between it and the edges of the window.
pub const MARGIN: f32 = 16.0;
// How far a handle reaches to each side of the player's edge.
const REACH: f32 = 4.0;
const CORNER: f32 = 14.0;

// The size of the player in the corner, which the user changes by its edges.
#[derive(Default)]
pub struct MiniFrame {
    drag: Option<Drag>,
}

struct Drag {
    edge: Edge,
    mouse: Point<Pixels>,
    first_width: f32,
    width: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    // The one towards the page, which is on the left unless pages start on the right.
    Side,
    Top,
    Corner,
}

#[derive(Clone, Copy, Debug)]
pub enum Pull {
    Start(Edge, Point<Pixels>),
    Move(Point<Pixels>),
    End,
}

impl MiniFrame {
    // A window that has become too small for the wanted size gets a smaller player until it grows again.
    pub fn width(&self, window: &Window, cx: &App) -> f32 {
        fit(self.drag.as_ref().map_or(cx.global::<Settings>().mini_width, |drag| drag.width), window)
    }

    pub fn height(width: f32) -> f32 {
        width / ASPECT
    }

    // For something else that needs room above or below the player.
    pub fn fit_above(width: f32, height: f32) -> f32 {
        width.min(height * ASPECT).max(MIN_WIDTH)
    }

    pub fn pull(&mut self, pull: Pull, window: &Window, cx: &mut App) {
        match pull {
            Pull::Start(edge, mouse) => {
                let width = self.width(window, cx);
                self.drag = Some(Drag { edge, mouse, first_width: width, width });
            }
            Pull::Move(mouse) => {
                let Some(drag) = &mut self.drag else { return };
                let (left, up) = (f32::from(drag.mouse.x - mouse.x), f32::from(drag.mouse.y - mouse.y));
                let out = if cx.direction().is_rtl() { -left } else { left };
                let growth = match drag.edge {
                    Edge::Side => out,
                    Edge::Top => up * ASPECT,
                    // The corner stays on the diagonal, as close to the mouse as it gets.
                    Edge::Corner => (out * ASPECT + up) * ASPECT / (ASPECT * ASPECT + 1.0),
                };
                drag.width = fit(drag.first_width + growth, window);
            }
            Pull::End => {
                let Some(drag) = self.drag.take().filter(|drag| drag.width != drag.first_width) else { return };
                cx.global_mut::<Settings>().mini_width = drag.width.round();
                cx.global::<Settings>().save(cx);
            }
        }
    }

    // An invisible layer over the player. A drag goes on outside it, so it listens to the whole window.
    pub fn handles<F: Fn(Pull, &mut Window, &mut App) + 'static>(&self, on_pull: F) -> impl IntoElement + use<F> {
        let dragged = self.drag.as_ref().map(|drag| drag.edge);
        let on_pull = Rc::new(on_pull);
        // The button can be released before the next frame, which would tell about the drag.
        let is_pressed = Rc::new(Cell::new(dragged.is_some()));
        canvas(
            move |bounds, window, _| {
                if let Some(edge) = dragged {
                    // Nothing on the page reacts to the mouse meanwhile.
                    let page = Bounds { origin: Point::default(), size: window.viewport_size() };
                    return vec![(edge, window.insert_hitbox(page, HitboxBehavior::BlockMouse))];
                }
                let (reach, corner) = (px(REACH), px(CORNER));
                let start = bounds.origin - point(reach, reach);
                let areas = [
                    (Edge::Side, size(reach * 2.0, bounds.size.height + reach)),
                    (Edge::Top, size(bounds.size.width + reach, reach * 2.0)),
                    (Edge::Corner, size(corner, corner)),
                ];
                let is_rtl = window.is_rtl();
                let areas = areas.map(|(edge, size)| {
                    let left = if is_rtl { bounds.right() + reach - size.width } else { start.x };
                    (edge, Bounds::new(point(left, start.y), size))
                });
                areas.map(|(edge, area)| (edge, window.insert_hitbox(area, HitboxBehavior::BlockMouse))).into()
            },
            move |_, hitboxes, window, _| {
                for (edge, hitbox) in &hitboxes {
                    window.set_cursor_style(edge.cursor(window.is_rtl()), hitbox);
                }
                window.on_mouse_event({
                    let (on_pull, is_pressed) = (on_pull.clone(), is_pressed.clone());
                    move |event: &MouseDownEvent, phase, window, cx| {
                        if phase != DispatchPhase::Bubble || event.button != MouseButton::Left {
                            return;
                        }
                        let hit = hitboxes.iter().rev().find(|(_, hitbox)| hitbox.is_hovered(window));
                        if let Some(&(edge, _)) = hit {
                            is_pressed.set(true);
                            on_pull(Pull::Start(edge, event.position), window, cx);
                            cx.stop_propagation();
                        }
                    }
                });
                window.on_mouse_event({
                    let (on_pull, is_pressed) = (on_pull.clone(), is_pressed.clone());
                    move |event: &MouseMoveEvent, phase, window, cx| {
                        if phase != DispatchPhase::Capture || !is_pressed.get() {
                            return;
                        }
                        if event.pressed_button == Some(MouseButton::Left) {
                            on_pull(Pull::Move(event.position), window, cx);
                        } else {
                            is_pressed.set(false);
                            on_pull(Pull::End, window, cx);
                        }
                    }
                });
                window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                    if phase == DispatchPhase::Capture && event.button == MouseButton::Left && is_pressed.take() {
                        on_pull(Pull::End, window, cx);
                        cx.stop_propagation();
                    }
                });
            },
        )
        .absolute()
        .inset_0()
    }
}

impl Edge {
    fn cursor(self, is_rtl: bool) -> CursorStyle {
        match self {
            Self::Side => CursorStyle::ResizeLeftRight,
            Self::Top => CursorStyle::ResizeUpDown,
            Self::Corner if is_rtl => CursorStyle::ResizeUpRightDownLeft,
            Self::Corner => CursorStyle::ResizeUpLeftDownRight,
        }
    }
}

fn fit(width: f32, window: &Window) -> f32 {
    let page = window.viewport_size();
    let tallest = f32::from(page.height) - TOP_BAR - 2.0 * MARGIN;
    width.min(f32::from(page.width) / 2.0).min(tallest * ASPECT).max(MIN_WIDTH)
}
