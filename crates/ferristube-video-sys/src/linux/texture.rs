use anyhow::{Context, Result, bail};
use ffmpeg_next::frame::Video;

use super::{Buffers, Planes};
use crate::software::{Shape, next_id};

pub enum Place {
    Memory(Planes),
    Card(Buffers),
}

pub struct Texture {
    place: Place,
    pub id: u64,
    pub width: u32,
    pub height: u32,
    // P010 instead of NV12: each sample takes 16 bits, and the upper 10 count.
    pub is_ten_bit: bool,
}

impl Texture {
    pub(super) fn empty(shape: Shape) -> Self {
        Self::new(Place::Memory(Planes::empty(shape)), shape, 0)
    }

    pub(super) fn on_card(buffers: Buffers) -> Self {
        let shape = buffers.shape();
        Self::new(Place::Card(buffers), shape, next_id())
    }

    fn new(place: Place, shape: Shape, id: u64) -> Self {
        let Shape { width, height, is_ten_bit } = shape;
        Self { place, id, width, height, is_ten_bit }
    }

    pub(super) fn shape(&self) -> Shape {
        Shape { width: self.width, height: self.height, is_ten_bit: self.is_ten_bit }
    }

    pub(super) fn fill(&mut self, frame: &Video, shape: Shape) -> Result<()> {
        let Place::Memory(planes) = &mut self.place else { bail!("this picture is on the graphics card") };
        planes.fill(frame, shape)?;
        self.id = next_id();
        Ok(())
    }

    // On the graphics card, if it is there.
    pub fn buffers(&self) -> Option<&Buffers> {
        match &self.place {
            Place::Card(buffers) => Some(buffers),
            Place::Memory(_) => None,
        }
    }

    // Has to be copied first if it's on the graphics card, which only happens once.
    pub fn planes(&self) -> Option<&Planes> {
        match &self.place {
            Place::Card(buffers) => buffers.planes(),
            Place::Memory(planes) => Some(planes),
        }
    }

    pub fn is_lost(&self) -> bool {
        false
    }

    // The picture's luma, then its chroma, without gaps between the rows. With 10 bits, each sample takes two bytes, the
    // lower one first.
    pub fn read_back(&self) -> Result<Vec<u8>> {
        Ok(self.planes().context("the graphics card doesn't give the picture")?.samples().to_vec())
    }
}
