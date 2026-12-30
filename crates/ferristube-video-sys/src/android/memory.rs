use anyhow::{Result, ensure};
use ffmpeg_next::frame::Video;

use crate::software::{Shape, rows};

pub struct Memory {
    samples: Vec<u8>,
    // Where chroma starts.
    middle: usize,
}

impl Memory {
    pub fn for_shape(shape: Shape) -> Self {
        let middle = shape.row() * shape.rows(0);
        Self { samples: Vec::with_capacity(middle * 3 / 2), middle }
    }

    pub fn fill(&mut self, frame: &Video, shape: Shape) -> Result<()> {
        self.samples.clear();
        for plane in 0..2 {
            for row in rows(frame, shape, plane) {
                self.samples.extend_from_slice(row?);
            }
        }
        ensure!(self.samples.len() == self.middle * 3 / 2, "the frame is too small");
        Ok(())
    }

    pub fn planes(&self) -> (&[u8], &[u8]) {
        self.samples.split_at(self.middle)
    }
}
