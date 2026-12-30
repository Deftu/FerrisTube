use std::fs::{read, write as write_file};
use std::path::Path;

use anyhow::{Context, Result};
use resvg::render;
use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg::{Options, Tree};

// The kinds of picture in the file, and how many pixels their sides have. Those for sharp screens have twice as many.
const KINDS: [(&[u8; 4], u32); 10] = [
    (b"icp4", 16),
    (b"ic11", 32),
    (b"icp5", 32),
    (b"ic12", 64),
    (b"ic07", 128),
    (b"ic13", 256),
    (b"ic08", 256),
    (b"ic14", 512),
    (b"ic09", 512),
    (b"ic10", 1024),
];
// Apple's template for icons leaves this much of each side free.
const MARGIN: f32 = 100.0 / 1024.0;

// An `.icns` file is a list of PNGs, each after its kind and its length.
pub fn write(logo: &Path, to: &Path) -> Result<()> {
    let drawing = read(logo).with_context(|| format!("reading {}", logo.display()))?;
    let drawing = Tree::from_data(&drawing, &Options::default()).context("the logo isn't an SVG")?;
    let mut pictures = Vec::new();
    for (kind, side) in KINDS {
        let picture = draw(&drawing, side)?;
        pictures.extend_from_slice(kind);
        pictures.extend_from_slice(&length(&picture)?);
        pictures.extend_from_slice(&picture);
    }
    let mut file = b"icns".to_vec();
    file.extend_from_slice(&length(&pictures)?);
    file.extend_from_slice(&pictures);
    write_file(to, file).with_context(|| format!("writing {}", to.display()))
}

// Counts the kind and itself too.
fn length(data: &[u8]) -> Result<[u8; 4]> {
    Ok(u32::try_from(data.len() + 8)?.to_be_bytes())
}

fn draw(drawing: &Tree, side: u32) -> Result<Vec<u8>> {
    let mut picture = Pixmap::new(side, side).context("the icon has no size")?;
    let side = side as f32;
    let (margin, size) = (side * MARGIN, drawing.size());
    let scale = (side - 2.0 * margin) / size.width().max(size.height());
    let start = |length: f32| (side - length * scale) / 2.0;
    let place = Transform::from_row(scale, 0.0, 0.0, scale, start(size.width()), start(size.height()));
    render(drawing, place, &mut picture.as_mut());
    picture.encode_png().context("encoding the icon")
}
