use std::time::Duration;

use gpui::App;

use super::view::{PlayerView, Shape};
use crate::motion::{APPEAR, VANISH};
use crate::settings::Settings;

// The controls are gone once this much of the player is covered.
const FADES_UNTIL: f32 = 1.0 / 3.0;
const SHOW_TIME: Duration = Duration::from_millis(250);
const HIDE_TIME: Duration = Duration::from_millis(100);

// What the page lays over the video in full screen.
#[derive(Clone, Copy, Default)]
pub struct Cover {
    // How far other videos have come up over it, of its height and in pixels.
    pub share: f32,
    pub height: f32,
    // At the top left, and over the right end of the controls.
    pub has_title: bool,
    pub has_buttons: bool,
    // How far down its button at the top right goes.
    pub corner: f32,
}

impl PlayerView {
    pub fn set_cover(&mut self, cover: Cover) {
        self.cover = cover;
    }

    // The controls go up with what covers the video, and fade on the way.
    pub(super) fn cover_height(&self) -> f32 {
        if self.shape == Shape::Page { self.cover.height } else { 0.0 }
    }

    pub(super) fn uncovered(&self) -> f32 {
        if self.shape == Shape::Page { (1.0 - self.cover.share / FADES_UNTIL).max(0.0) } else { 1.0 }
    }

    // How much a title and buttons that the page has over the video show. They leave room for whatever else opens.
    pub fn extras(&self) -> f32 {
        self.extras.value() * self.uncovered()
    }

    // The same for a button that is in one row with the controls.
    pub fn extra_control(&self) -> f32 {
        let has_row = !self.is_ad() && !self.is_small() && !self.progress.has_strip() && !self.has_ended();
        if has_row && self.status().is_some() { self.controls.value() * self.uncovered() } else { 0.0 }
    }

    pub(super) fn animate_extras(&mut self, are_controls_visible: bool) {
        let is_free = self.shape == Shape::Page && !self.is_ad() && self.menu.is_none() && self.context_menu.is_none();
        let is_seeking = self.previewed_time().is_some() || self.progress.has_strip() || self.progress.is_dragged();
        let (to, time, curve) = match are_controls_visible && is_free && !is_seeking {
            true => (1.0, SHOW_TIME, APPEAR),
            false => (0.0, HIDE_TIME, VANISH),
        };
        self.extras.go(to, time, curve);
    }

    // For what would lie under the title or the buttons.
    pub(super) fn below_title(&self, distance: f32) -> f32 {
        if self.cover.has_title && self.shape == Shape::Page { distance * self.extras.value() } else { 0.0 }
    }

    pub(super) fn below_corner(&self) -> f32 {
        if self.shape == Shape::Page { self.cover.corner } else { 0.0 }
    }

    pub(super) fn above_buttons(&self, distance: f32) -> f32 {
        if self.cover.has_buttons && self.shape == Shape::Page { distance * self.extras.value() } else { 0.0 }
    }

    // Whether Escape closes something in the player first.
    pub fn has_something_open(&self) -> bool {
        self.menu.is_some() || self.context_menu.is_some() || self.progress.has_strip()
    }

    // Whether turning the wheel over the video already does something.
    pub fn uses_wheel(&self, cx: &App) -> bool {
        self.is_ad()
            || self.has_something_open()
            || self.volume_panel.is_open()
            || cx.global::<Settings>().playback.wheel_changes_volume
    }

    pub fn is_in_ad(&self) -> bool {
        self.is_ad()
    }

    pub fn has_stats(&self) -> bool {
        self.are_stats_open
    }
}
