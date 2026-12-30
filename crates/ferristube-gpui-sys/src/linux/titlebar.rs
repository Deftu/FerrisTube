use gpui::prelude::*;
use gpui::{
    App, Bounds, Decorations, Div, PathBuilder, Pixels, Rgba, SharedString, Stateful, TitlebarOptions, Window,
    WindowButton, WindowButtonLayout, canvas, div, point, px,
};
use gpui_platform_linux::button_layout;

use super::on_top::close;

const BUTTON_WIDTH: f32 = 40.0;
const SIGN: f32 = 10.0;
const HOVER: f32 = 0.1;
const PRESS: f32 = 0.06;
const INACTIVE: f32 = 0.5;

pub fn titlebar(title: impl Into<SharedString>) -> TitlebarOptions {
    TitlebarOptions { title: Some(title.into()), appears_transparent: false, traffic_light_position: None }
}

pub fn buttons_left(window: &Window) -> f32 {
    width(&Buttons::of(window, true).left)
}

pub fn buttons_right(window: &Window) -> f32 {
    width(&Buttons::of(window, true).right)
}

fn width(buttons: &[Option<WindowButton>]) -> f32 {
    buttons.iter().flatten().count() as f32 * BUTTON_WIDTH
}

// On both sides, in the order that the person has chosen.
struct Buttons {
    left: Side,
    right: Side,
}

type Side = [Option<WindowButton>; 3];

impl Buttons {
    // None where the desktop puts a title bar of its own above the window. GNOME doesn't on Wayland.
    fn of(window: &Window, can_maximize: bool) -> Self {
        if !matches!(window.window_decorations(), Decorations::Client { .. }) || window.is_fullscreen() {
            return Self { left: [None; 3], right: [None; 3] };
        }
        let WindowButtonLayout { left, right } = button_layout().unwrap_or_else(WindowButtonLayout::linux_default);
        let known = window.window_controls();
        let kept = |button: &WindowButton| match button {
            WindowButton::Minimize => known.minimize,
            WindowButton::Maximize => known.maximize && can_maximize,
            WindowButton::Close => true,
        };
        let side = |buttons: Side| buttons.map(|button| button.filter(kept));
        Self { left: side(left), right: side(right) }
    }
}

pub fn window_buttons(color: Rgba, window: &Window, _: &App) -> Option<Div> {
    bar(&Buttons::of(window, true), color, window)
}

// Only minimize and close.
pub fn small_window_buttons(color: Rgba, window: &Window, _: &App) -> Option<Div> {
    bar(&Buttons::of(window, false), color, window)
}

// Goes into the upper right corner of the window. The buttons on the left hang out of it, at the other end of the window.
fn bar(buttons: &Buttons, color: Rgba, window: &Window) -> Option<Div> {
    let (left, right) = (width(&buttons.left), width(&buttons.right));
    if left + right == 0.0 {
        return None;
    }
    let color = if window.is_window_active() { color } else { color.opacity(INACTIVE) };
    let row = |side: &Side| div().flex().h_full().children(side.iter().flatten().map(|&button| view(button, color)));
    let start = f32::from(window.viewport_size().width) - right;
    let left = (left > 0.0).then(|| row(&buttons.left).absolute().top_0().left(px(-start)));
    Some(div().relative().flex().flex_none().w(px(right)).h_full().children(left).child(row(&buttons.right)))
}

fn view(button: WindowButton, color: Rgba) -> Stateful<Div> {
    let id = match button {
        WindowButton::Minimize => "minimize-window",
        WindowButton::Maximize => "maximize-window",
        WindowButton::Close => "close-window",
    };
    div()
        .id(id)
        // A press on the bar behind it would move the window.
        .occlude()
        .w(px(BUTTON_WIDTH))
        .h_full()
        .flex()
        .items_center()
        .justify_center()
        .hover(move |style| style.bg(color.opacity(HOVER)))
        .active(move |style| style.bg(color.opacity(PRESS)))
        .child(sign(button, color))
        .on_click(move |_, window, _| match button {
            WindowButton::Minimize => window.minimize_window(),
            WindowButton::Maximize => window.zoom_window(),
            WindowButton::Close => close(window),
        })
}

// Drawn, because no font with such signs is on every computer.
fn sign(button: WindowButton, color: Rgba) -> impl IntoElement {
    let draw = move |bounds: Bounds<Pixels>, (), window: &mut Window, _: &mut App| {
        let at = |x: f32, y: f32| bounds.origin + point(px(x * SIGN), px(y * SIGN));
        let lines: &[&[(f32, f32)]] = match button {
            WindowButton::Minimize => &[&[(0.0, 0.5), (1.0, 0.5)]],
            WindowButton::Maximize => &[&[(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0), (0.0, 0.0)]],
            WindowButton::Close => &[&[(0.0, 0.0), (1.0, 1.0)], &[(1.0, 0.0), (0.0, 1.0)]],
        };
        for line in lines {
            let mut path = PathBuilder::stroke(px(1.0));
            for (index, &(x, y)) in line.iter().enumerate() {
                if index == 0 {
                    path.move_to(at(x, y));
                } else {
                    path.line_to(at(x, y));
                }
            }
            if let Ok(path) = path.build() {
                window.paint_path(path, color);
            }
        }
    };
    canvas(|_, _, _| (), draw).size(px(SIGN))
}
