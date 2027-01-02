mod layers;
mod limits;
mod outline;
mod read;
mod shapes;
mod value;

use anyhow::{Context, Result};
use tiny_skia::{Pixmap, Transform};

use crate::layers::{Layer, Painter};
use crate::limits::Budget;

// A Lottie animation that was checked, so that drawing it never takes long.
#[derive(Debug)]
pub struct Animation {
    size: [f32; 2],
    rate: f32,
    first: f32,
    frames: f32,
    layers: Vec<Layer>,
    // Those that layers show as a whole.
    comps: Vec<Vec<Layer>>,
}

// Without colour where nothing is. Red, green, blue and alpha for each pixel, and the first three aren't multiplied.
pub struct Picture {
    pub side: u32,
    pub pixels: Vec<u8>,
}

// A part of a picture, in shares of its side.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl Animation {
    // An error for everything that it couldn't draw as it's meant to be.
    pub fn read(file: &[u8]) -> Result<Self> {
        read::animation(file)
    }

    pub fn rate(&self) -> f32 {
        self.rate
    }

    // How many pictures it has at its own rate.
    pub fn frames(&self) -> u32 {
        self.frames.ceil().max(1.0) as u32
    }

    // In a square. One that isn't square itself is in its middle.
    pub fn draw(&self, frame: u32, side: u32) -> Result<Picture> {
        let mut picture = Pixmap::new(side, side).context("the picture has no size")?;
        let [width, height] = self.size;
        let scale = side as f32 / width.max(height);
        let middle = [width, height].map(|length| (side as f32 - length * scale) / 2.0);
        let base = Transform::from_row(scale, 0.0, 0.0, scale, middle[0], middle[1]);
        let time = self.first + (frame as f32).min(self.frames - 0.01);
        let mut painter = Painter { comps: &self.comps, rate: self.rate, budget: Budget::picture() };
        painter.layers(&self.layers, time, (base, 1.0), &mut picture, 0)?;
        let pixels = picture.pixels().iter().flat_map(|pixel| {
            let pixel = pixel.demultiply();
            [pixel.red(), pixel.green(), pixel.blue(), pixel.alpha()]
        });
        Ok(Picture { side, pixels: pixels.collect() })
    }
}

impl Picture {
    // Around everything that can be seen well.
    pub fn drawn_area(&self) -> Option<Area> {
        const SEEN: u8 = 100;
        let side = self.side as usize;
        let (mut left, mut top, mut right, mut bottom) = (side, side, 0, 0);
        for (index, pixel) in self.pixels.as_chunks::<4>().0.iter().enumerate() {
            if pixel[3] >= SEEN {
                let (x, y) = (index % side, index / side);
                (left, top, right, bottom) = (left.min(x), top.min(y), right.max(x + 1), bottom.max(y + 1));
            }
        }
        let share = |place: usize| place as f32 / side as f32;
        (left < right).then(|| Area { left: share(left), top: share(top), right: share(right), bottom: share(bottom) })
    }
}
