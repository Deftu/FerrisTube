// Changed for FerrisTube. See PATCHES.md.
mod color;
#[cfg(not(target_os = "windows"))]
mod params;
#[cfg(not(target_os = "windows"))]
mod picture;
#[cfg(not(target_os = "windows"))]
mod sphere;

use crate::{Corners, DevicePixels, ScaledPixels, Size};
use std::{any::Any, fmt, sync::Arc};

pub use color::{DisplayLight, HdrParams, VideoFilter};
#[cfg(not(target_os = "windows"))]
pub use params::VideoParams;
#[cfg(not(target_os = "windows"))]
pub use picture::*;
#[cfg(not(target_os = "windows"))]
pub use sphere::*;

/// The YCbCr matrix a [`VideoFrame`] was encoded with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VideoMatrix {
    /// Standard definition.
    Bt601,
    /// High definition.
    Bt709,
    /// Ultra high definition and HDR.
    Bt2020,
}

/// How bright the values of a [`VideoFrame`] are.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum VideoTransfer {
    /// As bright as everything else in the window.
    Sdr,
    /// SMPTE ST 2084, in the colors of BT.2020.
    Pq {
        /// The brightest the video gets, in nits.
        peak: f32,
    },
    /// ARIB STD-B67, in the colors of BT.2020.
    Hlg,
}

/// An NV12 or P010 picture. On Windows it's a texture shared with an NT handle and a keyed mutex,
/// which writer and renderer both hold under key 0.
#[derive(Clone)]
pub struct VideoFrame {
    /// The texture's NT handle.
    #[cfg(target_os = "windows")]
    pub handle: isize,
    /// Where the picture is.
    #[cfg(not(target_os = "windows"))]
    pub picture: VideoPicture,
    /// How the picture is changed while it's drawn.
    #[cfg(not(target_os = "windows"))]
    pub filter: Option<VideoFilter>,
    /// The key that a renderer caches it under. Never reuse one: on Windows it stands for a texture,
    /// elsewhere for one picture.
    pub id: u64,
    /// The picture's size.
    pub size: Size<DevicePixels>,
    /// How to convert the frame to RGB.
    pub matrix: VideoMatrix,
    /// How bright the frame's values are.
    pub transfer: VideoTransfer,
    /// Whether samples use 0-255 instead of 16-235.
    pub full_range: bool,
    /// Whether the picture is P010 instead of NV12.
    pub ten_bit: bool,
    /// Keeps the picture alive while the frame is in use.
    pub keepalive: Arc<dyn Any + Send + Sync>,
}

/// Supplies the frame a painted video shows, asked each time a window is drawn.
pub trait VideoSource: Send + Sync {
    /// The frame to show now. On Windows it must be on the adapter with the LUID `adapter`. On
    /// Linux that is the graphics card's place on the PCI bus. 0 stands for a card without a place, and
    /// for the only one there is on other systems.
    fn frame(&self, adapter: i64) -> Option<VideoFrame>;

    /// Shows what lies below it instead, blurred by this standard deviation in pixels. Only one of them in a window, and
    /// only where the renderer can: elsewhere nothing is drawn.
    fn blurs_below(&self) -> Option<f32> {
        None
    }
}

/// A [`VideoSource`] stored in the scene.
#[derive(Clone)]
pub struct PaintedVideo {
    /// Supplies the frames.
    pub source: Arc<dyn VideoSource>,
    /// The radii the video's corners are clipped to.
    pub corner_radii: Corners<ScaledPixels>,
}

impl fmt::Debug for PaintedVideo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PaintedVideo").finish_non_exhaustive()
    }
}
