// Written for FerrisTube. See PATCHES.md.

/// Where the picture of a [`VideoFrame`](crate::VideoFrame) is: a buffer of CoreVideo with a plane
/// for luma and one for chroma, which is also what the hardware decoders give.
#[cfg(any(target_os = "macos", target_os = "ios"))]
pub type VideoPicture = objc2_core_foundation::CFRetained<objc2_core_video::CVPixelBuffer>;

/// Where the picture of a [`VideoFrame`](crate::VideoFrame) is.
#[cfg(not(any(target_os = "macos", target_os = "ios")))]
#[derive(Clone)]
pub enum VideoPicture {
    /// In memory. The renderer uploads it once for each frame.
    Planes(std::sync::Arc<dyn VideoPlanes>),
    /// In a buffer of Android's, where its decoders put them. The renderer reads it on the graphics card.
    #[cfg(target_os = "android")]
    HardwareBuffer(std::sync::Arc<dyn VideoHardwareBuffer>),
    /// On the graphics card. The renderer reads it there, without a copy.
    #[cfg(target_os = "linux")]
    DmaBuf(std::sync::Arc<dyn VideoBuffers>),
}

/// A picture in an `AHardwareBuffer`, whose decoder is done with it.
#[cfg(target_os = "android")]
pub trait VideoHardwareBuffer: Send + Sync {
    /// The buffer, which stays as long as this does.
    fn buffer(&self) -> Option<std::ptr::NonNull<std::ffi::c_void>>;
    /// The renderer can't take it, on this phone. Later pictures should come in memory.
    fn refuse(&self);
    /// What gets the picture's samples, if anything waits for them. Asked each time it's drawn, and only
    /// true once. Luma comes first, then chroma, without gaps between the rows.
    fn wanted_samples(&self) -> Option<Box<dyn FnOnce(Vec<u8>) + Send>>;
}

/// A picture on the graphics card, in NV12 or P010, whose decoder is done with it.
#[cfg(target_os = "linux")]
pub trait VideoBuffers: Send + Sync {
    /// Luma, then chroma.
    fn plane(&self, plane: usize) -> Option<VideoBuffer<'_>>;
    /// The same picture in memory, for a renderer that can't take the buffers. Later pictures should
    /// then come in memory right away.
    fn planes(&self) -> Option<&dyn VideoPlanes>;
}

/// Where one plane of a picture is.
#[cfg(target_os = "linux")]
pub struct VideoBuffer<'a> {
    /// The DMA-BUF.
    pub file: std::os::fd::BorrowedFd<'a>,
    /// The samples, as a code of `drm_fourcc.h`.
    pub format: u32,
    /// How they are laid out, from the same file.
    pub modifier: u64,
    /// Where the plane starts.
    pub offset: u64,
    /// From one row to the next, in bytes.
    pub pitch: u64,
}

/// A picture in memory, in NV12 or P010 and without gaps between the rows.
#[cfg(not(any(target_os = "macos", target_os = "ios")))]
pub trait VideoPlanes: Send + Sync {
    /// As many samples as the picture has pixels.
    fn luma(&self) -> &[u8];
    /// Pairs of samples, half as many across and down.
    fn chroma(&self) -> &[u8];
}

/// Shows one buffer, whose colors are those of `Window::paint_surface`.
#[cfg(any(target_os = "macos", target_os = "ios"))]
pub(crate) struct StillVideo {
    picture: VideoPicture,
    id: u64,
}

// SAFETY: retaining and releasing a CoreVideo buffer is thread-safe, and nothing here writes to it.
#[cfg(any(target_os = "macos", target_os = "ios"))]
unsafe impl Send for StillVideo {}
// SAFETY: as above.
#[cfg(any(target_os = "macos", target_os = "ios"))]
unsafe impl Sync for StillVideo {}

#[cfg(any(target_os = "macos", target_os = "ios"))]
impl StillVideo {
    pub(crate) fn new(picture: VideoPicture) -> Self {
        use std::sync::atomic::{AtomicU64, Ordering};

        // Counts down, away from the ids of the app's own videos.
        static NEXT_ID: AtomicU64 = AtomicU64::new(u64::MAX);
        Self {
            picture,
            id: NEXT_ID.fetch_sub(1, Ordering::Relaxed),
        }
    }
}

#[cfg(any(target_os = "macos", target_os = "ios"))]
impl crate::VideoSource for StillVideo {
    fn frame(&self, _: i64) -> Option<crate::VideoFrame> {
        use objc2_core_video::{CVPixelBufferGetHeight, CVPixelBufferGetWidth};

        let side = |length: usize| crate::DevicePixels(length as i32);
        Some(crate::VideoFrame {
            picture: self.picture.clone(),
            filter: None,
            id: self.id,
            size: crate::size(
                side(CVPixelBufferGetWidth(&self.picture)),
                side(CVPixelBufferGetHeight(&self.picture)),
            ),
            matrix: crate::VideoMatrix::Bt601,
            transfer: crate::VideoTransfer::Sdr,
            full_range: true,
            ten_bit: false,
            keepalive: std::sync::Arc::new(()),
        })
    }
}
