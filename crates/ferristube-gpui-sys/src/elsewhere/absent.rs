use anyhow::{Result, bail};
#[cfg(target_os = "linux")]
use gpui::App;
use gpui::{Bounds, Corners, DevicePixels, Pixels, Point, Size, Window};

// Without a place on the desktop, full screen switches without its animation, and never asks for a curtain.
pub fn place_on_screen(_: &Window) -> Option<Bounds<DevicePixels>> {
    None
}

pub fn display_on_screen(_: &Window) -> Option<Bounds<DevicePixels>> {
    None
}

pub enum Curtain {}

impl Curtain {
    pub fn over(_: &Window) -> Result<Self> {
        bail!("windows can't be covered here")
    }

    pub fn take(&self, _: Point<DevicePixels>) {
        match *self {}
    }

    pub fn give_back(&self) {
        match *self {}
    }

    pub fn is_settled(&self) -> bool {
        match *self {}
    }

    pub fn has_failed(&self) -> bool {
        match *self {}
    }
}

pub enum LastFrame {}

impl LastFrame {
    pub fn of_next(_: &Window) -> Option<Self> {
        None
    }

    pub fn instead_of_next(_: &Window, _: Size<DevicePixels>) -> Option<Self> {
        None
    }

    pub fn see_through(_: &Window, _: Size<DevicePixels>) -> Option<Self> {
        None
    }

    pub fn paint(&self, _: &mut Window, _: Bounds<Pixels>, _: Corners<Pixels>) {
        match *self {}
    }

    pub fn paint_over(
        &self,
        _: &mut Window,
        _: Bounds<Pixels>,
        _: Corners<Pixels>,
        _: (Bounds<Pixels>, Pixels),
        _: f32,
    ) {
        match *self {}
    }
}

// HDR videos are fitted into SDR.
#[cfg(target_os = "linux")]
pub fn shows_hdr(_: &Window) -> bool {
    false
}

#[cfg(target_os = "linux")]
pub fn watch_display(_: &Window, _: &App) {}

pub fn set_shortcut_icons(_: u16) -> Result<()> {
    Ok(())
}
