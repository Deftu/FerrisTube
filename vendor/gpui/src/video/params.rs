// Written for FerrisTube. See PATCHES.md.
use crate::{Bounds, HdrParams, PaintSurface, ScaledPixels, VideoFrame};
use std::{mem, slice};

/// What the shaders for a video take: numbers in groups of four, so that Metal and WGSL lay them
/// out in the same way.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
#[allow(missing_docs)]
pub struct VideoParams {
    pub bounds: [f32; 4],
    pub content_mask: [f32; 4],
    pub corner_radii: [f32; 4],
    /// The YCbCr to RGB matrix, with the offset last.
    pub rows: [[f32; 4]; 3],
    /// [`HdrParams`] in their order.
    pub hdr: [[f32; 4]; 3],
    /// How far chroma samples move from between two luma columns onto the left one, the sharpness,
    /// and 1 for HDR.
    pub options: [f32; 4],
}

impl VideoParams {
    /// For a window in SDR.
    pub fn new(surface: &PaintSurface, frame: &VideoFrame) -> Self {
        let area = |bounds: Bounds<ScaledPixels>| {
            let Bounds { origin, size } = bounds;
            [origin.x.0, origin.y.0, size.width.0, size.height.0]
        };
        let radii = surface.video.corner_radii;
        let hdr = HdrParams::new(frame.transfer, None, frame.filter);
        let rows = frame.rgb_rows();
        Self {
            bounds: area(surface.bounds),
            content_mask: area(surface.content_mask.bounds),
            corner_radii: [
                radii.top_left.0,
                radii.top_right.0,
                radii.bottom_right.0,
                radii.bottom_left.0,
            ],
            // The numbers of an HDR video aren't colors yet, so its shader has the filter.
            rows: match frame.filter {
                Some(filter) if hdr.is_none() => filter.apply(rows),
                _ => rows,
            },
            hdr: hdr.map_or([[0.0; 4]; 3], |hdr| hdr.rows()),
            options: [
                0.5 / frame.size.width.0.max(1) as f32,
                frame.filter.map_or(0.0, |filter| filter.sharpness),
                if hdr.is_some() { 1.0 } else { 0.0 },
                0.0,
            ],
        }
    }

    /// The same, for a buffer of the graphics card.
    pub fn as_bytes(&self) -> &[u8] {
        // SAFETY: there are only `f32` in it, so it has no gaps and every byte is set.
        unsafe { slice::from_raw_parts((&raw const *self).cast(), mem::size_of::<Self>()) }
    }
}
