use std::time::Duration;

use crate::App;

/// How drawing, animations, scrolling and tooltips behave, for apps that let the user choose.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Feel {
    /// The least time between two drawn frames of a window. A video that calls
    /// [`Window::request_present`](crate::Window::request_present) from
    /// [`Window::on_next_refresh`](crate::Window::on_next_refresh) isn't held back by it.
    pub frame_interval: Option<Duration>,
    /// The same for a window that isn't active, if it's longer.
    pub inactive_frame_interval: Option<Duration>,
    /// What the time that passes in animations and springs is multiplied by.
    pub animation_speed: f32,
    /// Whether a notch of the mouse wheel glides instead of jumping.
    pub glides: bool,
    /// What the distance of a notch of the mouse wheel is multiplied by.
    pub wheel_speed: f32,
    /// How long the mouse has to rest before a tooltip shows, or `None` for no tooltips.
    pub tooltip_delay: Option<Duration>,
}

impl Default for Feel {
    fn default() -> Self {
        Self {
            frame_interval: None,
            inactive_frame_interval: None,
            animation_speed: 1.,
            glides: true,
            wheel_speed: 1.,
            tooltip_delay: Some(Duration::from_millis(500)),
        }
    }
}

impl Feel {
    pub(crate) fn interval(&self, is_active: bool) -> Option<Duration> {
        self.frame_interval
            .max(self.inactive_frame_interval.filter(|_| !is_active))
    }
}

impl App {
    /// See [`Feel`].
    pub fn feel(&self) -> &Feel {
        &self.feel
    }

    /// Takes effect at once. See [`Feel`].
    pub fn set_feel(&mut self, feel: Feel) {
        self.feel = feel;
    }

    pub(crate) fn glides_scrolling(&self) -> bool {
        self.feel.glides && !self.reduce_motion
    }
}
