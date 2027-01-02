use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, ensure};
use ferristube_lottie::Animation;
use futures::channel::mpsc::UnboundedSender;
use gpui::RenderImage;
use image::{Frame, RgbaImage};

// The pictures of an animation come in images with a few of them, so that the first ones are there soon.
pub const COLUMNS: u32 = 4;
pub const PICTURES: u32 = 12;

const RATE: f32 = 60.0;
const LARGEST_SIDE: u32 = 256;
// Of all pictures together.
const MOST_BYTES: u64 = 16 << 20;
// Behind by more than this, it gives up.
const LATEST: Duration = Duration::from_millis(500);

pub struct Plan {
    pub count: u32,
    pub each: Duration,
    side: u32,
    // How many pictures of the file go by for each of these.
    step: f32,
}

impl Plan {
    pub fn new(animation: &Animation, side: u32) -> Self {
        let side = side.clamp(1, LARGEST_SIDE);
        let bytes = u64::from(side) * u64::from(side) * 4;
        let mut step = (animation.rate() / RATE).max(1.0);
        let count = |step: f32| (animation.frames() as f32 / step).ceil().max(1.0) as u32;
        while u64::from(count(step)) * bytes > MOST_BYTES {
            step *= 2.0;
        }
        Self { count: count(step), each: Duration::from_secs_f32(step / animation.rate()), side, step }
    }

    pub fn draw(&self, animation: &Animation, strips: &UnboundedSender<Arc<RenderImage>>) -> Result<()> {
        let started = Instant::now();
        for first in (0..self.count).step_by(PICTURES as usize) {
            ensure!(started.elapsed() < self.each * first + LATEST, "this device draws it too slowly");
            let strip = self.strip(animation, first..(first + PICTURES).min(self.count))?;
            // Nobody waits for the rest.
            if strips.unbounded_send(strip).is_err() {
                break;
            }
        }
        Ok(())
    }

    fn strip(&self, animation: &Animation, pictures: std::ops::Range<u32>) -> Result<Arc<RenderImage>> {
        let rows = (pictures.end - pictures.start).div_ceil(COLUMNS);
        let (side, across) = (self.side as usize, (self.side * COLUMNS) as usize);
        let mut pixels = vec![0; across * side * rows as usize * 4];
        for (place, index) in pictures.enumerate() {
            let picture = animation.draw((index as f32 * self.step) as u32, self.side)?;
            let corner = (place / COLUMNS as usize) * side * across + (place % COLUMNS as usize) * side;
            // The edges stay clear, as they could mix with the picture beside it.
            for y in 1..side.saturating_sub(1) {
                let from = picture.pixels[y * side * 4..][..side * 4].as_chunks::<4>().0;
                let to = pixels[(corner + y * across) * 4..][..side * 4].as_chunks_mut::<4>().0;
                for (to, [red, green, blue, alpha]) in to.iter_mut().zip(from).skip(1).take(side.saturating_sub(2)) {
                    // GPUI's images have blue first.
                    *to = [*blue, *green, *red, *alpha];
                }
            }
        }
        let image = RgbaImage::from_raw(across as u32, self.side * rows, pixels).context("the size is wrong")?;
        Ok(Arc::new(RenderImage::new(vec![Frame::new(image)])))
    }
}
