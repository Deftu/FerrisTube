use gpui::{App, Window};
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTONULL, MonitorFromRect};
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowPlacement, GetWindowRect, IsZoomed, SET_WINDOW_POS_FLAGS, SW_SHOWMAXIMIZED, SW_SHOWNOACTIVATE, SWP_NOSIZE,
    SetWindowPlacement, WINDOWPLACEMENT,
};

use super::geometry::area_of;
use super::on_top::handle;
use super::shaped::{hold, let_go, place_around, set_place};
use crate::Shape;

// To the edges of the screen, in Windows' units.
const MARGIN: f32 = 16.0;

// How a window was before `reshape_window`.
#[derive(Clone, Copy)]
pub struct OldShape {
    place: RECT,
    placement: WINDOWPLACEMENT,
}

// Gives a window this height and shape around the same middle, as far as its screen has room. It keeps the shape until
// it's restored.
pub fn reshape_window(window: &Window, shape: Shape, height: f32, cx: &App) -> Option<OldShape> {
    // Both are for what is inside, which can be larger or smaller than usual.
    let ui_scale = window.ui_scale();
    let (shape, height) = (shape.scaled(ui_scale), height * ui_scale);
    let window = handle(window)?;
    let old = OldShape::of(window)?;
    hold(window, shape)?;
    // GPUI hears about the new size while it changes, which it can't handle while the window is borrowed.
    let place = async move {
        leave_maximized(window, old.placement.rcNormalPosition);
        if let Some(place) = place_around(window, height, &old.place, MARGIN) {
            set_place(window, place, SWP_NOSIZE);
            set_place(window, place, SET_WINDOW_POS_FLAGS(0));
        }
    };
    cx.foreground_executor().spawn(place).detach();
    Some(old)
}

impl OldShape {
    fn of(window: HWND) -> Option<Self> {
        let mut place = RECT::default();
        let mut placement = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        // SAFETY: both outlive the calls, and `placement` has its size filled in.
        unsafe {
            GetWindowRect(window, &mut place).ok()?;
            GetWindowPlacement(window, &mut placement).ok()?;
        }
        Some(Self { place, placement })
    }

    // Onto the nearest screen if the one it was on is gone.
    pub fn restore(self, window: &Window, cx: &App) {
        let Some(window) = handle(window) else { return };
        cx.foreground_executor().spawn(async move { self.put_back(window) }).detach();
    }

    fn put_back(self, window: HWND) {
        let_go(window);
        leave_maximized(window, self.placement.rcNormalPosition);
        let place = on_a_screen(self.place);
        // A screen with another scale changes the window's size, so it has to be there first.
        set_place(window, place, SWP_NOSIZE);
        if self.placement.showCmd == SW_SHOWMAXIMIZED.0 as u32 {
            set_placement(window, &self.placement);
        } else {
            set_place(window, place, SET_WINDOW_POS_FLAGS(0));
        }
    }
}

fn leave_maximized(window: HWND, normal: RECT) {
    // SAFETY: only asks for the state, and a window that is gone gives false.
    if unsafe { IsZoomed(window) }.as_bool() {
        set_placement(
            window,
            &WINDOWPLACEMENT {
                length: size_of::<WINDOWPLACEMENT>() as u32,
                showCmd: SW_SHOWNOACTIVATE.0 as u32,
                rcNormalPosition: normal,
                ..Default::default()
            },
        );
    }
}

fn on_a_screen(place: RECT) -> RECT {
    // SAFETY: `place` outlives both calls.
    let (own, nearest) =
        unsafe { (MonitorFromRect(&place, MONITOR_DEFAULTTONULL), MonitorFromRect(&place, MONITOR_DEFAULTTONEAREST)) };
    if !own.is_invalid() {
        return place;
    }
    let Some(screen) = area_of(nearest) else { return place };
    let width = (place.right - place.left).min(screen.right - screen.left);
    let height = (place.bottom - place.top).min(screen.bottom - screen.top);
    let left = place.left.min(screen.right - width).max(screen.left);
    let top = place.top.min(screen.bottom - height).max(screen.top);
    RECT { left, top, right: left + width, bottom: top + height }
}

fn set_placement(window: HWND, placement: &WINDOWPLACEMENT) {
    // SAFETY: `placement` outlives the call, which fails without harm if the window is gone by now.
    if let Err(error) = unsafe { SetWindowPlacement(window, placement) } {
        log::error!("the window didn't change its state: {error}");
    }
}
