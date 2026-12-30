use std::sync::Arc;

use anyhow::{Context, Result};
use gpui::{Bounds, DevicePixels, Point, Window, point, size};
use gpui_renderer_d3d11::{Curtain as Shared, ShownIn};
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Dwm::{DWMWA_TRANSITIONS_FORCEDISABLED, DwmSetWindowAttribute};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, GW_HWNDPREV, GWL_EXSTYLE, GetWindow, GetWindowLongPtrW, HWND_TOP, HWND_TOPMOST,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SetWindowPos, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::core::{BOOL, w};

use super::geometry::{display, picture};
use super::on_top::handle;

// Lies over the whole display, right above a window, and shows what that window draws. Windows can't resize a window
// together with its content, but behind this nobody sees it. The mouse goes through it.
pub struct Curtain {
    shared: Arc<Shared>,
    window: HWND,
}

impl Curtain {
    pub fn over(window: &Window) -> Result<Self> {
        let covered = handle(window).context("the window has no handle")?;
        let place = display(covered).context("the window is on no display")?;
        let (width, height) = (place.right - place.left, place.bottom - place.top);
        let style = WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT;
        // SAFETY: the class is Windows' own, whose windows let the mouse through. GPUI's window is alive while it's
        // borrowed, and owns the new one, which keeps that above it.
        let curtain = unsafe {
            CreateWindowExW(
                style,
                w!("STATIC"),
                None,
                WS_POPUP,
                place.left,
                place.top,
                width,
                height,
                Some(covered),
                None,
                None,
                None,
            )
        }
        .context("the curtain wasn't created")?;
        let this = Self { shared: Shared::over(covered.0 as isize, curtain.0 as isize), window: curtain };
        let is_off = BOOL::from(true);
        // SAFETY: `is_off` outlives the call, and the window belongs to this thread. It stays right above the covered
        // one, wherever that is among the others.
        unsafe {
            let size = size_of::<BOOL>() as u32;
            let _ = DwmSetWindowAttribute(curtain, DWMWA_TRANSITIONS_FORCEDISABLED, (&raw const is_off).cast(), size);
            let is_topmost = GetWindowLongPtrW(covered, GWL_EXSTYLE) & WS_EX_TOPMOST.0 as isize != 0;
            let top = if is_topmost { HWND_TOPMOST } else { HWND_TOP };
            let above = GetWindow(covered, GW_HWNDPREV).ok().filter(|above| *above != curtain).unwrap_or(top);
            let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW;
            SetWindowPos(curtain, Some(above), 0, 0, 0, 0, flags).context("the curtain wasn't shown")?;
        }
        Ok(this)
    }

    // From one of the next frames on, the window is empty and this shows its content, `offset` away from the corner
    // of the display.
    pub fn take(&self, offset: Point<DevicePixels>) {
        self.shared.show_in(ShownIn::Curtain([offset.x.0, offset.y.0]));
    }

    pub fn give_back(&self) {
        self.shared.show_in(ShownIn::Window);
    }

    // Whether the last wish is done.
    pub fn is_settled(&self) -> bool {
        self.shared.is_settled()
    }

    pub fn has_failed(&self) -> bool {
        self.shared.has_failed()
    }
}

impl Drop for Curtain {
    fn drop(&mut self) {
        // SAFETY: the window belongs to this thread. If its owner is gone already, so is it, and this fails.
        let _ = unsafe { DestroyWindow(self.window) };
    }
}

// Where the window's content is on the desktop, in the screens' own pixels.
pub fn place_on_screen(window: &Window) -> Option<Bounds<DevicePixels>> {
    picture(handle(window)?).map(bounds)
}

// Of the whole display that the window is on.
pub fn display_on_screen(window: &Window) -> Option<Bounds<DevicePixels>> {
    display(handle(window)?).map(bounds)
}

fn bounds(place: RECT) -> Bounds<DevicePixels> {
    let extent = size(DevicePixels(place.right - place.left), DevicePixels(place.bottom - place.top));
    Bounds::new(point(DevicePixels(place.left), DevicePixels(place.top)), extent)
}
