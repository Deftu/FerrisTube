use std::rc::Rc;

use gpui::prelude::*;
use gpui::{Bounds, Div, Pixels, canvas, div, fill, point, px, size};
use qrcode::{Color, QrCode};

use crate::theme::{black, white};

// Readers need this much white around it, in modules.
const MARGIN: usize = 4;

#[derive(Clone)]
pub struct Qr {
    width: usize,
    dark: Rc<[bool]>,
}

impl Qr {
    // Nothing for a text that is too long.
    pub fn new(text: &str) -> Option<Self> {
        let code = QrCode::new(text).ok()?;
        let dark = code.to_colors().into_iter().map(|color| color == Color::Dark).collect();
        Some(Self { width: code.width(), dark })
    }

    // Dark on white in both themes, because not every reader takes it the other way round.
    pub fn view(&self, side: f32) -> Div {
        let this = self.clone();
        let paint = canvas(
            |_, _, _| {},
            move |bounds, (), window, _| {
                let count = this.width + 2 * MARGIN;
                // Whole pixels, or thin lines show between the modules.
                let scale = window.scale_factor();
                let module = (f32::from(bounds.size.width) * scale / count as f32).floor().max(1.0) / scale;
                let whole = |length: f32| (length * scale).round() / scale;
                let side = module * this.width as f32;
                let centered =
                    |start: Pixels, room: Pixels| px(whole(f32::from(start) + (f32::from(room) - side) / 2.0));
                let start =
                    point(centered(bounds.origin.x, bounds.size.width), centered(bounds.origin.y, bounds.size.height));
                for (y, row) in this.dark.chunks_exact(this.width).enumerate() {
                    let mut x = 0;
                    for run in row.chunk_by(|a, b| a == b) {
                        if run[0] {
                            let origin = start + point(px(module * x as f32), px(module * y as f32));
                            let area = Bounds::new(origin, size(px(module * run.len() as f32), px(module)));
                            window.paint_quad(fill(area, black(1.0)));
                        }
                        x += run.len();
                    }
                }
            },
        );
        div().size(px(side)).flex_none().rounded(px(12.0)).bg(white(1.0)).child(paint.size_full())
    }
}
