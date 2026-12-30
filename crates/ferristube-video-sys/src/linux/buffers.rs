use std::os::fd::BorrowedFd;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Context, Result, bail, ensure};
use ffmpeg_next::Error;
use ffmpeg_next::ffi::{AV_HWFRAME_MAP_READ, AVDRMFrameDescriptor, AVPixelFormat, av_frame_ref, av_hwframe_map};
use ffmpeg_next::format::Pixel;
use ffmpeg_next::frame::Video;

use super::Planes;
use super::device::{fetch, stored_format};
use crate::software::Shape;

// Set once the window can't take them, so that later pictures are copied by the decoder and not while drawing.
static ARE_REFUSED: AtomicBool = AtomicBool::new(false);

// A picture on the graphics card, as DMA-BUFs. The decoder doesn't write to it as long as this is there.
pub struct Buffers {
    mapped: Video,
    source: Video,
    shape: Shape,
    planes: OnceLock<Option<Planes>>,
}

// One of the two planes, which is alone in its layer of the picture.
pub struct Plane<'a> {
    pub file: BorrowedFd<'a>,
    // The kernel's code for the samples, and for how they are laid out.
    pub format: u32,
    pub modifier: u64,
    pub offset: u64,
    pub pitch: u64,
}

impl Buffers {
    // Waits until the picture is decoded.
    pub(super) fn of(frame: &Video) -> Result<Self> {
        let is_ten_bit = match stored_format(frame) {
            Some(Pixel::NV12) => false,
            Some(Pixel::P010LE) => true,
            other => bail!("pictures in {other:?} can't be shown"),
        };
        // The buffers can have more rows than the picture, and both formats need even sides.
        let even = |side: u32| (side & !1).max(2);
        let shape = Shape { width: even(frame.width()), height: even(frame.height()), is_ten_bit };
        let (mut mapped, mut source) = (Video::empty(), Video::empty());
        // SAFETY: the frame is alive, and both new ones hold references to what they need of it.
        unsafe {
            let code = av_frame_ref(source.as_mut_ptr(), frame.as_ptr());
            ensure!(code >= 0, "keeping a picture: {}", Error::from(code));
            (*mapped.as_mut_ptr()).format = AVPixelFormat::AV_PIX_FMT_DRM_PRIME as i32;
            let code = av_hwframe_map(mapped.as_mut_ptr(), frame.as_ptr(), AV_HWFRAME_MAP_READ as i32);
            ensure!(code >= 0, "sharing a picture: {}", Error::from(code));
        }
        let buffers = Self { mapped, source, shape, planes: OnceLock::new() };
        for plane in 0..2 {
            buffers.plane(plane).context("the picture isn't in two simple planes")?;
        }
        Ok(buffers)
    }

    pub(super) fn are_refused() -> bool {
        ARE_REFUSED.load(Ordering::Relaxed)
    }

    // For whoever can't take or can't make them.
    pub fn refuse() {
        if !ARE_REFUSED.swap(true, Ordering::Relaxed) {
            log::info!("the graphics card's pictures go through memory");
        }
    }

    pub(super) fn shape(&self) -> Shape {
        self.shape
    }

    // Luma, then chroma. None for a layout with more to it, like compressed pictures.
    pub fn plane(&self, plane: usize) -> Option<Plane<'_>> {
        // SAFETY: `data[0]` of such a frame is a description that lives as long as the frame.
        let described = unsafe { (*self.mapped.as_ptr()).data[0].cast::<AVDRMFrameDescriptor>().as_ref() }?;
        let layer = described.layers.get(..usize::try_from(described.nb_layers).ok()?)?.get(plane)?;
        if described.nb_layers != 2 || layer.nb_planes != 1 {
            return None;
        }
        let place = &layer.planes[0];
        let objects = described.objects.get(..usize::try_from(described.nb_objects).ok()?)?;
        let object = objects.get(usize::try_from(place.object_index).ok()?)?;
        if object.fd < 0 {
            return None;
        }
        Some(Plane {
            // SAFETY: the mapped frame closes it when it goes, and `self` is borrowed until then.
            file: unsafe { BorrowedFd::borrow_raw(object.fd) },
            format: layer.format,
            modifier: object.format_modifier,
            offset: u64::try_from(place.offset).ok()?,
            pitch: u64::try_from(place.pitch).ok()?,
        })
    }

    // The same in memory, for a window that can't take the buffers. Later pictures come in memory right away.
    pub(super) fn planes(&self) -> Option<&Planes> {
        let copy = || {
            let mut fetched = Video::empty();
            let mut planes = Planes::empty(self.shape);
            fetch(&self.source, &mut fetched).and_then(|()| planes.fill(&fetched, self.shape)).map(|()| planes)
        };
        let planes = self.planes.get_or_init(|| copy().inspect_err(|error| log::warn!("a picture: {error:#}")).ok());
        planes.as_ref()
    }
}
