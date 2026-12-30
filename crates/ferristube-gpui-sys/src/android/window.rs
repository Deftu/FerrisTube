use anyhow::Result;
use gpui::{App, Div, Pixels, Rgba, SharedString, Size, TitlebarOptions, Window};

use crate::{ProgramIcon, Progress};

// Android has one window for the app, and decides about its size and place by itself.

pub fn titlebar(title: impl Into<SharedString>) -> TitlebarOptions {
    TitlebarOptions { title: Some(title.into()), appears_transparent: true, traffic_light_position: None }
}

pub fn buttons_left(_: &Window) -> f32 {
    0.0
}

pub fn buttons_right(_: &Window) -> f32 {
    0.0
}

pub fn window_buttons(_: Rgba, _: &Window, _: &App) -> Option<Div> {
    None
}

pub fn small_window_buttons(_: Rgba, _: &Window, _: &App) -> Option<Div> {
    None
}

pub fn double_click(_: &Window) {}

pub fn can_stay_on_top(_: &Window) -> bool {
    false
}

pub fn keep_on_top(_: &Window, _: bool) {}

pub fn bring_to_front(_: &Window, _: &App) {}

pub fn close_window(_: &mut Window, cx: &App) {
    cx.quit();
}

pub fn hide_window(_: &Window, _: &App) {}

pub fn is_window_hidden(window: &Window) -> bool {
    !window.is_window_active()
}

// Its small window belongs to the media session instead.
#[derive(Clone, Copy, Debug)]
pub struct FloatingPlace(());

impl FloatingPlace {
    pub fn beside(_: &Window, _: f32) -> Option<Self> {
        None
    }

    pub fn of(_: &Window) -> Option<Self> {
        None
    }
}

pub fn float_window(_: &mut Window, _: f32, _: FloatingPlace) {}

pub fn set_floating_ratio(_: &Window, _: f32) {}

pub struct Taskbar;

impl Taskbar {
    pub fn of(_: &Window) -> Result<Self> {
        Ok(Self)
    }

    pub fn show(&self, _: Progress, _: &App) {}
}

pub fn set_window_icon(_: &Window, _: ProgramIcon) -> Result<()> {
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindowPlace {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
    pub is_maximized: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Showing {
    Usual,
    Hidden,
    Behind,
}

impl WindowPlace {
    pub fn of(_: &Window) -> Option<Self> {
        None
    }
}

pub fn show_window(_: &mut Window, _: Option<WindowPlace>, _: bool, _: Showing, _: &App) {}

pub fn set_smallest_size(_: &Window, _: Size<Pixels>, _: &App) {}

pub fn screen_room(_: &Window) -> Option<(f32, f32)> {
    None
}

pub enum OldShape {}

impl OldShape {
    pub fn restore(self, _: &Window, _: &App) {
        match self {}
    }
}

pub fn reshape_window(_: &Window, _: Size<Pixels>, _: Size<Pixels>, _: &App) -> Option<OldShape> {
    None
}
