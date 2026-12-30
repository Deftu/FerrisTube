use gpui::{App, Window};

use crate::{Shape, Side, Standing, Widths};

// Windows can't get smaller here than they were allowed to be when they opened, so none gets a shape of its own.
pub enum OldShape {}

impl OldShape {
    pub fn restore(self, _: &Window, _: &App) {
        match self {}
    }
}

pub fn reshape_window(_: &Window, _: Shape, _: f32, _: &App) -> Option<OldShape> {
    None
}

pub fn has_own_shape(_: &Window) -> bool {
    false
}

pub fn standing(_: &Window) -> Standing {
    Standing::Fixed
}

pub fn widen_window(_: &Window, _: Widths, _: Side, _: &App) -> Option<Side> {
    None
}

pub fn narrow_window(_: &Window, _: &App) {}

pub fn change_shape(_: &Window, _: Shape, _: &App) {}
