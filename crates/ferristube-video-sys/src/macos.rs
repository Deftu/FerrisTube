mod decoder;
mod hdr_decoders;

pub use hdr_decoders::HdrDecoders;

use std::ptr::{NonNull, null_mut};
use std::slice;
use std::sync::Arc;

use anyhow::{Context, Result, ensure};
use ffmpeg_next::codec::Context as CodecContext;
use ffmpeg_next::frame::Video;
use ffmpeg_next::util::color::Range;
use objc2_core_foundation::{CFBoolean, CFDictionary, CFNumber, CFRetained, CFString, CFType};
use objc2_core_video::{
    CVPixelBuffer, CVPixelBufferGetBaseAddressOfPlane, CVPixelBufferGetBytesPerRowOfPlane,
    CVPixelBufferGetHeightOfPlane, CVPixelBufferLockBaseAddress, CVPixelBufferLockFlags, CVPixelBufferPool,
    CVPixelBufferUnlockBaseAddress, kCVPixelBufferHeightKey, kCVPixelBufferIOSurfacePropertiesKey,
    kCVPixelBufferMetalCompatibilityKey, kCVPixelBufferPixelFormatTypeKey, kCVPixelBufferWidthKey,
    kCVPixelFormatType_420YpCbCr8BiPlanarFullRange as FULL_8,
    kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange as LIMITED_8,
    kCVPixelFormatType_420YpCbCr10BiPlanarFullRange as FULL_10,
    kCVPixelFormatType_420YpCbCr10BiPlanarVideoRange as LIMITED_10, kCVReturnSuccess,
};

use self::decoder::{VideoToolbox, decoded, has_ten_bits};
use crate::software::{Shape, next_id, rows};
use crate::watch::Looks;

// There is just one to choose from.
pub fn usual_adapter() -> Option<i64> {
    Some(0)
}

pub struct Gpu {
    decoder: Option<VideoToolbox>,
    pool: Option<Pool>,
}

struct Pool {
    shape: Shape,
    is_full_range: bool,
    buffers: CFRetained<CVPixelBufferPool>,
}

impl Gpu {
    pub fn open(_: Option<i64>) -> Result<Self> {
        Ok(Self { decoder: VideoToolbox::find(), pool: None })
    }

    // Whether there is anything to attach.
    pub fn decodes(&self) -> bool {
        self.decoder.is_some()
    }

    // Without VideoToolbox, the decoder gives ordinary frames.
    pub fn attach(&self, decoder: &mut CodecContext) {
        if let Some(own) = &self.decoder {
            own.attach(decoder);
        }
    }

    // Only one that can be drawn as it is. Any other means that the processor has to decode this video.
    pub fn is_hardware_frame(frame: &Video) -> bool {
        decoded(frame).is_some()
    }

    // FFmpeg starts VideoToolbox again by itself, for example after sleep.
    pub fn is_lost(&self) -> bool {
        false
    }

    // Shares the decoder's own picture. The decoder doesn't use that memory again while anybody holds it.
    pub fn copy(&mut self, frame: &Video, _: Option<Looks<'_>>) -> Result<Arc<Texture>> {
        let buffer = decoded(frame).context("not a hardware frame")?;
        let is_ten_bit = has_ten_bits(&buffer);
        // Both formats need even sides.
        let even = |side: u32| (side & !1).max(2);
        let (width, height) = (even(frame.width()), even(frame.height()));
        Ok(Arc::new(Texture { buffer, id: next_id(), width, height, is_ten_bit }))
    }

    pub fn upload(&mut self, frame: &Video, _: &mut Vec<u8>, _: Option<Looks<'_>>) -> Result<Arc<Texture>> {
        let shape = Shape::of(frame)?;
        let is_full_range = frame.color_range() == Range::JPEG;
        let pool = match self.pool.take() {
            Some(pool) if pool.shape == shape && pool.is_full_range == is_full_range => pool,
            _ => Pool { shape, is_full_range, buffers: new_pool(shape, is_full_range)? },
        };
        let pool = self.pool.insert(pool);
        let mut buffer = null_mut();
        // SAFETY: the pool is alive, and the out pointer outlives the call.
        let status = unsafe { CVPixelBufferPool::create_pixel_buffer(None, &pool.buffers, NonNull::from(&mut buffer)) };
        ensure!(status == kCVReturnSuccess, "CoreVideo has no room for a picture: {status}");
        let buffer = NonNull::new(buffer).context("CoreVideo gave no picture")?;
        // SAFETY: the call above succeeded, and its result is ours to release.
        let buffer = unsafe { CFRetained::from_raw(buffer) };
        fill(&buffer, frame, shape)?;
        let Shape { width, height, is_ten_bit } = shape;
        Ok(Arc::new(Texture { buffer, id: next_id(), width, height, is_ten_bit }))
    }
}

// Its buffers can be read by Metal without a copy, and are used again once nobody holds them.
fn new_pool(shape: Shape, is_full_range: bool) -> Result<CFRetained<CVPixelBufferPool>> {
    // The renderer goes by the buffer's format, so it has to say what the samples are.
    let format = match (shape.is_ten_bit, is_full_range) {
        (false, false) => LIMITED_8,
        (false, true) => FULL_8,
        (true, false) => LIMITED_10,
        (true, true) => FULL_10,
    };
    let (width, height) = (CFNumber::new_i64(shape.width.into()), CFNumber::new_i64(shape.height.into()));
    let format = CFNumber::new_i64(format.into());
    let surface = CFDictionary::<CFString, CFType>::empty();
    // SAFETY: these are constants of CoreVideo.
    let keys: [&CFString; 5] = unsafe {
        [
            kCVPixelBufferPixelFormatTypeKey,
            kCVPixelBufferWidthKey,
            kCVPixelBufferHeightKey,
            kCVPixelBufferIOSurfacePropertiesKey,
            kCVPixelBufferMetalCompatibilityKey,
        ]
    };
    let is_for_metal = CFBoolean::new(true);
    let values: [&CFType; 5] = [&format, &width, &height, surface.as_opaque(), is_for_metal];
    let attributes = CFDictionary::from_slices(&keys, &values);
    let mut pool = null_mut();
    // SAFETY: the attributes have the types that CoreVideo expects, and the out pointer outlives the call.
    let status =
        unsafe { CVPixelBufferPool::create(None, None, Some(attributes.as_opaque()), NonNull::from(&mut pool)) };
    ensure!(status == kCVReturnSuccess, "CoreVideo makes no pictures of this size: {status}");
    let pool = NonNull::new(pool).context("CoreVideo gave no pool")?;
    // SAFETY: the call above succeeded, and its result is ours to release.
    Ok(unsafe { CFRetained::from_raw(pool) })
}

fn fill(buffer: &CVPixelBuffer, frame: &Video, shape: Shape) -> Result<()> {
    let picture = Locked::new(buffer, CVPixelBufferLockFlags(0))?;
    for plane in 0..2 {
        let (start, stride) = picture.plane(plane, shape)?;
        for (index, row) in rows(frame, shape, plane).enumerate() {
            let row = row?;
            // SAFETY: `plane` checked that this many rows of this length are there, and the buffer is new, so nothing
            // else uses it.
            unsafe { start.add(index * stride).copy_from_nonoverlapping(row.as_ptr(), row.len()) };
        }
    }
    Ok(())
}

// The buffer's memory stays in place until this is dropped.
struct Locked<'a> {
    buffer: &'a CVPixelBuffer,
    flags: CVPixelBufferLockFlags,
}

impl<'a> Locked<'a> {
    fn new(buffer: &'a CVPixelBuffer, flags: CVPixelBufferLockFlags) -> Result<Self> {
        // SAFETY: the buffer is alive, and unlocked with the same flags in `drop`.
        let status = unsafe { CVPixelBufferLockBaseAddress(buffer, flags) };
        ensure!(status == kCVReturnSuccess, "the picture's memory isn't there: {status}");
        Ok(Self { buffer, flags })
    }

    // Where it starts, and how far apart its rows are.
    fn plane(&self, plane: usize, shape: Shape) -> Result<(*mut u8, usize)> {
        let start = CVPixelBufferGetBaseAddressOfPlane(self.buffer, plane).cast::<u8>();
        let stride = CVPixelBufferGetBytesPerRowOfPlane(self.buffer, plane);
        let rows = CVPixelBufferGetHeightOfPlane(self.buffer, plane);
        ensure!(
            !start.is_null() && stride >= shape.row() && rows >= shape.rows(plane),
            "the picture has another size than expected"
        );
        Ok((start, stride))
    }
}

impl Drop for Locked<'_> {
    fn drop(&mut self) {
        // SAFETY: `new` locked it with the same flags.
        unsafe { CVPixelBufferUnlockBaseAddress(self.buffer, self.flags) };
    }
}

pub struct Texture {
    buffer: CFRetained<CVPixelBuffer>,
    pub id: u64,
    pub width: u32,
    pub height: u32,
    // 10 bits per sample, in the upper end of 16.
    pub is_ten_bit: bool,
}

// SAFETY: CoreVideo counts references on any thread, and nothing writes to the buffer once it's in here.
unsafe impl Send for Texture {}
// SAFETY: as above.
unsafe impl Sync for Texture {}

impl Texture {
    pub fn buffer(&self) -> CFRetained<CVPixelBuffer> {
        self.buffer.clone()
    }

    pub fn is_lost(&self) -> bool {
        false
    }

    // The picture's luma, then its chroma, without gaps between the rows. With 10 bits, each sample takes two bytes, the
    // lower one first.
    pub fn read_back(&self) -> Result<Vec<u8>> {
        let shape = Shape { width: self.width, height: self.height, is_ten_bit: self.is_ten_bit };
        let picture = Locked::new(&self.buffer, CVPixelBufferLockFlags::ReadOnly)?;
        let mut samples = Vec::with_capacity(shape.row() * shape.rows(0) * 3 / 2);
        for plane in 0..2 {
            let (start, stride) = picture.plane(plane, shape)?;
            for row in 0..shape.rows(plane) {
                // SAFETY: `plane` checked that this many rows of this length are there, and nobody writes to them.
                samples.extend_from_slice(unsafe { slice::from_raw_parts(start.add(row * stride), shape.row()) });
            }
        }
        Ok(samples)
    }
}
