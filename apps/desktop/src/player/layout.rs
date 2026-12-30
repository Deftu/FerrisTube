use gpui::{Hsla, Pixels, Size};

use crate::theme::black;

// Narrower than this, the website packs the controls closer together.
const NARROW: f32 = 528.0;
pub const BACKDROP: f32 = 0.4;

pub struct Layout {
    pub width: f32,
    pub bar: f32,
    pub pill: f32,
    // How wide a button is in the pill at the right, and in the one with Next.
    pub button: f32,
    pub icon: f32,
    pub play_icon: f32,
    pub side: f32,
    pub text: f32,
    pub knob: f32,
    // How wide the picture over the progress bar is.
    pub preview: f32,
    pub bezel: f32,
    pub bezel_text: f32,
    // Behind the controls.
    pub backdrop: Hsla,
    pub is_narrow: bool,
}

impl Layout {
    pub fn new(player: Size<Pixels>, is_small: bool) -> Self {
        let width = f32::from(player.width);
        // The size isn't known before the first frame.
        let is_known = width > 0.0;
        let common = Self {
            width,
            bar: 56.0,
            pill: 40.0,
            button: 48.0,
            icon: 24.0,
            play_icon: 38.0,
            side: 12.0,
            text: 14.0,
            knob: 20.0,
            preview: 243.0,
            bezel: 78.0,
            bezel_text: 19.0,
            backdrop: black(BACKDROP),
            is_narrow: false,
        };
        if is_small {
            Self {
                bar: 8.0,
                text: 12.0,
                knob: 12.0,
                preview: 160.0,
                bezel: 52.0,
                bezel_text: 14.0,
                is_narrow: true,
                ..common
            }
        } else if is_known && width < NARROW {
            Self { button: 40.0, icon: 20.0, play_icon: 32.0, text: 12.0, bezel: 64.0, is_narrow: true, ..common }
        } else {
            common
        }
    }
}
