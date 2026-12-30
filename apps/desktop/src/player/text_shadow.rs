use gpui::prelude::*;
use gpui::{Div, div, px};

use crate::theme::black;

pub const BELOW: &[(f32, f32)] = &[(0.0, 1.0)];
pub const AROUND: &[(f32, f32)] = &[(-1.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0)];

// GPUI has no shadows for text, so the same text goes under it once for each offset.
pub fn shadowed(offsets: &[(f32, f32)], opacity: f32, text: impl Fn() -> Div) -> Div {
    let shadows =
        offsets.iter().map(|&(x, y)| text().absolute().left(px(x)).top(px(y)).w_full().text_color(black(opacity)));
    div().relative().children(shadows).child(text().relative())
}
