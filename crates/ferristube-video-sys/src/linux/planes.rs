use anyhow::{Result, ensure};
use ffmpeg_next::frame::Video;

use crate::software::{Shape, rows};

// A picture in memory: luma, then chroma, without gaps between the rows.
pub struct Planes {
    samples: Vec<u8>,
    // Where chroma starts.
    middle: usize,
}

impl Planes {
    pub(super) fn empty(shape: Shape) -> Self {
        let middle = shape.row() * shape.rows(0);
        Self { samples: Vec::with_capacity(middle * 3 / 2), middle }
    }

    pub(super) fn fill(&mut self, frame: &Video, shape: Shape) -> Result<()> {
        self.samples.clear();
        for plane in 0..2 {
            for row in rows(frame, shape, plane) {
                self.samples.extend_from_slice(row?);
            }
        }
        ensure!(self.samples.len() == self.middle * 3 / 2, "the frame is too small");
        Ok(())
    }

    pub fn luma(&self) -> &[u8] {
        &self.samples[..self.middle]
    }

    pub fn chroma(&self) -> &[u8] {
        &self.samples[self.middle..]
    }

    pub(super) fn samples(&self) -> &[u8] {
        &self.samples
    }
}
