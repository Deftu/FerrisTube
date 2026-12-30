use gpui::{Pixels, Size, Window, px, size};

use super::on_top::keep_on_top;

const MIN_WIDTH: f32 = 160.0;
const MIN_HEIGHT: f32 = 144.0;
// Of the screen's width and height.
const FIRST_SIZE: f32 = 0.2;
const USUAL_WIDTH: f32 = 400.0;

// How large the picture of a floating window is. Where it is belongs to the desktop.
#[derive(Clone, Copy, Debug)]
pub struct FloatingPlace(Size<Pixels>);

impl FloatingPlace {
    // `ratio` is the width divided by the height.
    pub fn beside(window: &Window, ratio: f32) -> Option<Self> {
        let wanted = super::screen_room(window)
            .map_or(USUAL_WIDTH, |(width, height)| (width * FIRST_SIZE).min(height * FIRST_SIZE * ratio));
        let width = wanted.max(MIN_WIDTH).max(MIN_HEIGHT * ratio);
        Some(Self(size(px(width.round()), px((width / ratio).round()))))
    }

    pub fn of(window: &Window) -> Option<Self> {
        Some(Self(window.viewport_size()))
    }
}

// Above all others where the desktop lets programs do that.
pub fn float_window(window: &mut Window, _: f32, place: FloatingPlace) {
    window.resize(place.0);
    keep_on_top(window, true);
}

pub fn set_floating_ratio(_: &Window, _: f32) {}
