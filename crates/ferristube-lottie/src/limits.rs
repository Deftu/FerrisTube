use anyhow::{Context, Result, ensure};
use tiny_skia::{Rect, Transform};

// The files come from the network. An animation of a button has about a tenth of each.
pub const FILE: usize = 512 << 10;
pub const SIDE: f32 = 4096.0;
pub const RATE: f32 = 120.0;
pub const SECONDS: f32 = 5.0;
pub const NUMBER: f32 = 100_000.0;
pub const NESTING: usize = 12;
pub const COPIES: f32 = 64.0;
pub const CORNERS: f32 = 128.0;
pub const DASHES: f32 = 1000.0;
pub const STOPS: usize = 64;
// In pixels from the corner of a picture. Much further out, tiny-skia's numbers overflow.
const FAR: f32 = 8192.0;

// What may be left to do, for a whole file or for one picture of it.
pub struct Budget {
    layers: usize,
    surfaces: usize,
    items: usize,
    points: usize,
}

impl Budget {
    pub const fn file() -> Self {
        Self { layers: 300, surfaces: 0, items: 30_000, points: 60_000 }
    }

    pub const fn picture() -> Self {
        Self { layers: 300, surfaces: 64, items: 2_000, points: 60_000 }
    }

    pub fn layer(&mut self) -> Result<()> {
        take(&mut self.layers, 1, "layers")
    }

    pub fn surface(&mut self) -> Result<()> {
        take(&mut self.surfaces, 1, "surfaces")
    }

    pub fn items(&mut self, count: usize) -> Result<()> {
        take(&mut self.items, count, "parts")
    }

    pub fn points(&mut self, count: usize) -> Result<()> {
        take(&mut self.points, count, "points")
    }
}

// Whether something in this area can be seen at all. `more` is how far a line reaches beyond it.
pub fn shows(area: Rect, more: f32, matrix: Transform) -> Result<bool> {
    let (wide, tall) = matrix.get_scale();
    let more = more * wide.max(tall);
    let area = area.transform(matrix).context("a shape has no size")?;
    let furthest = [area.left(), area.top(), area.right(), area.bottom()].into_iter().map(f32::abs).fold(0.0, f32::max);
    ensure!(furthest + more < FAR, "it draws far outside its picture");
    const FLAT: f32 = 0.001;
    Ok(more > 0.0 || area.width() > FLAT && area.height() > FLAT)
}

fn take(left: &mut usize, count: usize, what: &str) -> Result<()> {
    ensure!(*left >= count, "it has too many {what}");
    *left -= count;
    Ok(())
}
