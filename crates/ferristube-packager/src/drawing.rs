use std::fs::read;
use std::path::Path;
use std::slice::from_ref;

use anyhow::{Context, Result};
use resvg::render;
use resvg::tiny_skia::{Color, Pixmap, Transform};
use resvg::usvg::{Options, Tree};

pub fn read_drawing(path: &Path) -> Result<Tree> {
    read_with(path, &Options::default())
}

// For a drawing that has no colors.
pub fn read_drawing_in(path: &Path, color: &str) -> Result<Tree> {
    read_with(path, &Options { style_sheet: Some(format!("path {{ fill: {color} }}")), ..Options::default() })
}

fn read_with(path: &Path, options: &Options<'_>) -> Result<Tree> {
    let drawing = read(path).with_context(|| format!("reading {}", path.display()))?;
    Tree::from_data(&drawing, options).with_context(|| format!("{} isn't an SVG", path.display()))
}

// A square PNG with the drawing in the middle. `margin` is the part of each side that stays free.
pub fn draw(drawing: &Tree, side: u32, margin: f32, background: Option<Color>) -> Result<Vec<u8>> {
    draw_all(from_ref(drawing), side, margin, background)
}

// Each one lies over the one before.
pub fn draw_all(drawings: &[Tree], side: u32, margin: f32, background: Option<Color>) -> Result<Vec<u8>> {
    let mut picture = Pixmap::new(side, side).context("the icon has no size")?;
    if let Some(color) = background {
        picture.fill(color);
    }
    let side = side as f32;
    let room = side - 2.0 * side * margin;
    for drawing in drawings {
        let size = drawing.size();
        let scale = room / size.width().max(size.height());
        let start = |length: f32| (side - length * scale) / 2.0;
        let place = Transform::from_row(scale, 0.0, 0.0, scale, start(size.width()), start(size.height()));
        render(drawing, place, &mut picture.as_mut());
    }
    picture.encode_png().context("encoding the icon")
}
