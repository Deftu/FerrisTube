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

    // To be saved, as left, top, right and bottom.
    pub fn numbers(self) -> [i32; 4] {
        [0, 0, f32::from(self.0.width).round() as i32, f32::from(self.0.height).round() as i32]
    }

    // Nothing for a window without a size.
    pub fn from_numbers([left, top, right, bottom]: [i32; 4]) -> Option<Self> {
        (left < right && top < bottom).then(|| Self(size(px((right - left) as f32), px((bottom - top) as f32))))
    }
}

// Above all others where the desktop lets programs do that.
pub fn float_window(window: &mut Window, _: f32, place: FloatingPlace) {
    window.resize(place.0);
    keep_on_top(window, true);
}

pub fn set_floating_ratio(_: &Window, _: f32) {}
