use gpui::{TextSizes, WindowAppearance};
use std::{cell::Cell, time::Duration};

/// What the device and its settings say. The host reports it before the platform exists.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Environment {
    pub(crate) is_dark: bool,
    pub(crate) font_scale: f32,
    pub(crate) text_sizes: TextSizes,
    pub(crate) refresh_rate: f32,
    pub(crate) long_press: Duration,
}

impl Environment {
    pub(crate) fn appearance(self) -> WindowAppearance {
        if self.is_dark { WindowAppearance::Dark } else { WindowAppearance::Light }
    }
}

thread_local! {
    static CURRENT: Cell<Environment> = const {
        Cell::new(Environment {
            is_dark: false,
            font_scale: 1.0,
            text_sizes: TextSizes::USUAL,
            refresh_rate: 0.0,
            long_press: Duration::from_millis(400),
        })
    };
}

pub(crate) fn current() -> Environment {
    CURRENT.get()
}

/// Returns the one before.
pub(crate) fn replace(environment: Environment) -> Environment {
    CURRENT.replace(environment)
}

/// The display's rate in hertz, or 0 if it isn't known. For the main thread.
pub fn refresh_rate() -> f32 {
    current().refresh_rate
}
