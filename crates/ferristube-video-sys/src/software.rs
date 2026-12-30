use std::sync::atomic::{AtomicU64, Ordering};

use anyhow::{Context, Result, ensure};
use ffmpeg_next::format::Pixel;
use ffmpeg_next::frame::Video;

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

// Every picture has its own, because a renderer uploads one only once.
pub fn next_id() -> u64 {
    NEXT_ID.fetch_add(1, Ordering::Relaxed)
}

// What a frame in NV12 or P010 looks like in memory.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Shape {
    pub width: u32,
    pub height: u32,
    pub is_ten_bit: bool,
}

impl Shape {
    pub fn of(frame: &Video) -> Result<Self> {
        let is_ten_bit = frame.format() == Pixel::P010LE;
        ensure!(is_ten_bit || frame.format() == Pixel::NV12, "software frames must be NV12 or P010");
        // Both formats need even sides.
        let even = |side: u32| (side & !1).max(2);
        Ok(Self { width: even(frame.width()), height: even(frame.height()), is_ten_bit })
    }

    // Of luma, and also of chroma, which has half as many pairs.
    pub fn row(self) -> usize {
        self.width as usize * if self.is_ten_bit { 2 } else { 1 }
    }

    pub fn rows(self, plane: usize) -> usize {
        self.height as usize >> plane
    }
}

// The rows of a plane, without the gaps between them.
pub fn rows(frame: &Video, shape: Shape, plane: usize) -> impl Iterator<Item = Result<&[u8]>> {
    let rows = frame.data(plane).chunks(frame.stride(plane).max(1));
    rows.take(shape.rows(plane)).map(move |row| row.get(..shape.row()).context("the frame is too small"))
}
