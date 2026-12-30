// Written for FerrisTube. See PATCHES.md.
use crate::VideoFrame;
use parking_lot::Mutex;
use std::{any::Any, mem, slice, sync::Arc};

// The light around a video is much coarser than this.
const COPY_ROWS: f32 = 288.0;
const LONGEST_COPY: f32 = 1024.0;

/// Where a person looks, as directions that are 1 long.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SphereView {
    /// To the right on screen.
    pub right: [f32; 3],
    /// Up on screen.
    pub up: [f32; 3],
    /// To the middle of the screen. -Z is the front of the video.
    pub forward: [f32; 3],
    /// How far the end of the picture's longer side is from its middle, at a distance of 1.
    pub reach: f32,
}

/// What a video that goes all around a person is wrapped onto.
#[derive(Clone)]
pub enum SphereSurface {
    /// An equirectangular picture.
    Globe {
        /// Left, top, width and height of the part of the globe that the picture has.
        covers: [f32; 4],
    },
    /// Triangles.
    Mesh {
        /// The place of each corner, and where that is in the eye's part of the picture.
        corners: Arc<[[f32; 5]]>,
        /// Three for each triangle.
        indices: Arc<[u32]>,
    },
}

/// A view into such a video.
#[derive(Clone)]
pub struct SphereLook {
    /// What the picture is wrapped onto.
    pub surface: SphereSurface,
    /// Left, top, width and height of the part of the picture that shows.
    pub eye: [f32; 4],
    /// Where the person looks.
    pub view: SphereView,
}

/// Draws a video that goes all around a person. A [`VideoSource`](crate::VideoSource) asks for it by giving this as the
/// `keepalive` of its frames.
#[derive(Default)]
pub struct SphereVideo {
    held: Mutex<Option<(SphereLook, Arc<dyn Any + Send + Sync>)>>,
}

impl SphereVideo {
    /// Says how the current frame shows, and keeps what it needs alive in place of the frame before it.
    pub fn hold(&self, look: SphereLook, keepalive: Arc<dyn Any + Send + Sync>) {
        *self.held.lock() = Some((look, keepalive));
    }

    /// How the current frame shows, and what it needs.
    pub fn held(&self) -> Option<(SphereLook, Arc<dyn Any + Send + Sync>)> {
        self.held.lock().clone()
    }

    /// How the current frame shows.
    pub fn look(&self) -> Option<SphereLook> {
        self.held.lock().as_ref().map(|(look, _)| look.clone())
    }
}

/// What the shaders for such a video take besides [`VideoParams`](crate::VideoParams), also in groups of four.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
#[allow(missing_docs)]
pub struct SphereParams {
    /// The directions of the view. The last number is how far the right edge is from the middle at a distance of 1.
    pub right: [f32; 4],
    /// The same, for the upper edge.
    pub up: [f32; 4],
    pub forward: [f32; 4],
    pub eye: [f32; 4],
    /// Without a size, the globe is black, and lies behind a mesh that can leave places out.
    pub covers: [f32; 4],
    /// The numbers that stand for black, in luma and chroma.
    pub black: [f32; 4],
}

impl SphereParams {
    /// `aspect` is the one of the place that the video fills.
    pub fn new(look: &SphereLook, frame: &VideoFrame, aspect: f32) -> Self {
        let SphereView {
            right,
            up,
            forward,
            reach,
        } = look.view;
        let (across, down) = (reach * aspect.min(1.0), reach / aspect.max(1.0));
        let with = |[x, y, z]: [f32; 3], w| [x, y, z, w];
        // P010 has its 10 bits at the upper end of 16.
        let (luma, chroma) = match (frame.ten_bit, frame.full_range) {
            (true, true) => (0.0, 512.0 * 64.0 / 65535.0),
            (true, false) => (64.0 * 64.0 / 65535.0, 512.0 * 64.0 / 65535.0),
            (false, true) => (0.0, 128.0 / 255.0),
            (false, false) => (16.0 / 255.0, 128.0 / 255.0),
        };
        Self {
            right: with(right, across),
            up: with(up, down),
            forward: with(forward, 0.0),
            eye: look.eye,
            covers: match look.surface {
                SphereSurface::Globe { covers } => covers,
                SphereSurface::Mesh { .. } => [0.0; 4],
            },
            black: [luma, chroma, 0.0, 0.0],
        }
    }

    /// The same, for a buffer of the graphics card.
    pub fn as_bytes(&self) -> &[u8] {
        // SAFETY: there are only `f32` in it, so it has no gaps and every byte is set.
        unsafe { slice::from_raw_parts((&raw const *self).cast(), mem::size_of::<Self>()) }
    }
}

/// Width and height of the small copy of what shows, which the light around such a video is made of.
pub fn sphere_copy_size(aspect: f32) -> [u32; 2] {
    let rows = COPY_ROWS.min(LONGEST_COPY / aspect);
    [rows * aspect, rows].map(|side| side.round().max(1.0) as u32)
}
