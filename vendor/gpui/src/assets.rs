// Changed for FerrisTube. See PATCHES.md.
use crate::{DevicePixels, Hsla, Pixels, Result, Rgba, SharedString, Size, decode_still_image, size};
use parking_lot::Mutex;
use smallvec::SmallVec;

use image::{Delay, Frame};
use std::{
    borrow::Cow,
    fmt,
    hash::Hash,
    sync::atomic::{AtomicUsize, Ordering::SeqCst},
};

/// A source of assets for this app to use.
pub trait AssetSource: 'static + Send + Sync {
    /// Load the given asset from the source path.
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>>;

    /// List the assets at the given path.
    fn list(&self, path: &str) -> Result<Vec<SharedString>>;
}

impl AssetSource for () {
    fn load(&self, _path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        Ok(None)
    }

    fn list(&self, _path: &str) -> Result<Vec<SharedString>> {
        Ok(vec![])
    }
}

/// A unique identifier for the image cache
#[derive(Copy, Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct ImageId(pub usize);

#[derive(PartialEq, Eq, Hash, Clone, Copy)]
#[expect(missing_docs)]
pub struct RenderImageParams {
    pub image_id: ImageId,
    pub frame_index: usize,
}

/// A cached and processed image, in BGRA format
pub struct RenderImage {
    /// The ID associated with this image
    pub id: ImageId,
    /// The scale factor of this image on render.
    pub(crate) scale_factor: f32,
    data: SmallVec<[Frame; 1]>,
    encoded: Option<EncodedImage>,
}

// The atlas copies the pixels to the GPU. They're only decoded again if the atlas dropped them.
struct EncodedImage {
    bytes: Box<[u8]>,
    format: image::ImageFormat,
    average_color: Option<Hsla>,
    size: Size<DevicePixels>,
    pixels: Mutex<Option<Frame>>,
}

impl PartialEq for RenderImage {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl Eq for RenderImage {}

impl RenderImage {
    /// Create a new image from the given data.
    pub fn new(data: impl Into<SmallVec<[Frame; 1]>>) -> Self {
        static NEXT_ID: AtomicUsize = AtomicUsize::new(0);

        Self {
            id: ImageId(NEXT_ID.fetch_add(1, SeqCst)),
            scale_factor: 1.0,
            data: data.into(),
            encoded: None,
        }
    }

    /// Like [`RenderImage::new`], but a still image only keeps its pixels until they're uploaded.
    /// [`RenderImage::as_bytes`] returns `None` for it.
    pub(crate) fn from_encoded(
        mut data: SmallVec<[Frame; 1]>,
        bytes: Vec<u8>,
        format: image::ImageFormat,
    ) -> Self {
        if data.len() != 1 {
            return Self::new(data);
        }
        let frame = data.remove(0);
        let (width, height) = frame.buffer().dimensions();
        Self {
            encoded: Some(EncodedImage {
                average_color: average_color(frame.buffer().as_raw()),
                bytes: bytes.into_boxed_slice(),
                format,
                size: size(width.into(), height.into()),
                pixels: Mutex::new(Some(frame)),
            }),
            ..Self::new(SmallVec::new())
        }
    }

    pub(crate) fn bytes_to_upload(&self, frame_index: usize) -> Result<Cow<'_, [u8]>> {
        if let Some(encoded) = &self.encoded {
            let decoded = encoded.pixels.lock().take();
            let frame = match decoded {
                Some(frame) => frame,
                None => decode_still_image(&encoded.bytes, encoded.format)?,
            };
            return Ok(Cow::Owned(frame.into_buffer().into_raw()));
        }
        Ok(Cow::Borrowed(self.as_bytes(frame_index).expect(
            "It's the caller's job to pass a valid frame index",
        )))
    }

    /// Convert this image into a byte slice.
    pub fn as_bytes(&self, frame_index: usize) -> Option<&[u8]> {
        self.data
            .get(frame_index)
            .map(|frame| frame.buffer().as_raw().as_slice())
    }

    /// The color of a still image that was loaded, where vivid parts count more than grey ones. It was worked out when
    /// the image was decoded.
    pub fn average_color(&self) -> Option<Hsla> {
        self.encoded.as_ref()?.average_color
    }

    /// Get the size of this image, in pixels.
    pub fn size(&self, frame_index: usize) -> Size<DevicePixels> {
        if let Some(encoded) = &self.encoded {
            return encoded.size;
        }
        self.data
            .get(frame_index)
            .map(|frame| {
                let (width, height) = frame.buffer().dimensions();
                size(width.into(), height.into())
            })
            .unwrap_or_default()
    }

    /// Get the size of this image, in pixels for display, adjusted for the scale factor.
    pub(crate) fn render_size(&self, frame_index: usize) -> Size<Pixels> {
        self.size(frame_index)
            .map(|v| (v.0 as f32 / self.scale_factor).into())
    }

    /// Get the delay of this frame from the previous
    pub fn delay(&self, frame_index: usize) -> Delay {
        self.data
            .get(frame_index)
            .map(|frame| frame.delay())
            .unwrap_or(Delay::from_numer_denom_ms(100, 1))
    }

    /// Get the number of frames for this image.
    pub fn frame_count(&self) -> usize {
        if self.encoded.is_some() {
            1
        } else {
            self.data.len()
        }
    }
}

// Of BGRA pixels, from a few hundred of them.
fn average_color(pixels: &[u8]) -> Option<Hsla> {
    const SAMPLES: usize = 512;
    // A step without a common divisor with most widths, so that the samples don't end up in one column.
    let step = (pixels.len() / 4 / SAMPLES).max(1) | 1;
    let (mut sum, mut weights) = ([0.0_f32; 3], 0.0);
    for pixel in pixels.chunks_exact(4).step_by(step) {
        let [blue, green, red, alpha] = [pixel[0], pixel[1], pixel[2], pixel[3]].map(|value| f32::from(value) / 255.0);
        let vivid = red.max(green).max(blue) - red.min(green).min(blue);
        let weight = alpha * (0.05 + vivid);
        for (sum, value) in sum.iter_mut().zip([red, green, blue]) {
            *sum += value * weight;
        }
        weights += weight;
    }
    let [r, g, b] = sum.map(|sum| sum / weights);
    (weights > 0.0).then(|| Rgba { r, g, b, a: 1.0 }.into())
}

impl fmt::Debug for RenderImage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ImageData")
            .field("id", &self.id)
            .field("size", &self.size(0))
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use smallvec::SmallVec;

    #[test]
    fn empty_render_image_does_not_panic() {
        let image = RenderImage::new(SmallVec::new());
        assert_eq!(image.frame_count(), 0);
        assert_eq!(image.size(0), Size::default());
        assert_eq!(image.as_bytes(0), None);
        assert_eq!(image.render_size(0), Size::default());
        assert_eq!(image.delay(0), Delay::from_numer_denom_ms(100, 1));
        let _ = format!("{image:?}");
    }
}
