mod mesh;
mod mp4;
mod webm;

use std::sync::Arc;

use anyhow::Result;
use ferristube_video_sys::{Mesh, Pose, Sphere, Surface};

use crate::demux::Bytes;

// More than the description of the largest mesh takes. The bytes come from the network.
const LARGEST_HEADER: usize = 1 << 20;
const WHOLE: [f32; 4] = [0.0, 0.0, 1.0, 1.0];
const LEFT_HALF: [f32; 4] = [0.0, 0.0, 0.5, 1.0];
const UPPER_HALF: [f32; 4] = [0.0, 0.0, 1.0, 0.5];
const WEBM: [u8; 4] = [0x1a, 0x45, 0xdf, 0xa3];

// What YouTube says about a video that goes all around the person.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SphereFormat {
    // The file itself has the shape then.
    pub is_mesh: bool,
    // As `Sphere::eye`, if the file doesn't say.
    pub eye: [f32; 4],
}

// What the header of a file says.
#[derive(Default)]
struct Described {
    eye: Option<[f32; 4]>,
    pose: Pose,
    projection: Option<Projection>,
}

enum Projection {
    Globe { covers: [f32; 4] },
    // One for each eye, the left one first, or one for both.
    Mesh(Vec<Mesh>),
    Unknown,
}

// Nothing if the video has to play flat.
pub fn read(bytes: &dyn Bytes, format: SphereFormat) -> Result<Option<Arc<Sphere>>> {
    let described = Header::read(bytes)?.unwrap_or_default();
    let sphere = wrap(described, format);
    if sphere.is_none() {
        log::warn!("this 360-degree video plays flat, because its shape can't be read");
    }
    Ok(sphere.map(Arc::new))
}

fn wrap(described: Described, format: SphereFormat) -> Option<Sphere> {
    let Described { eye, pose, projection } = described;
    let eye = eye.unwrap_or(format.eye);
    let (surface, eye) = match projection {
        Some(Projection::Globe { covers }) => (Surface::Globe { covers }, eye),
        Some(Projection::Mesh(meshes)) => {
            // Each of two meshes has its own places in the whole picture.
            let eye = if meshes.len() > 1 { WHOLE } else { eye };
            (Surface::Mesh(meshes.into_iter().next()?), eye)
        }
        None if !format.is_mesh => (Surface::Globe { covers: WHOLE }, eye),
        Some(Projection::Unknown) | None => return None,
    };
    Some(Sphere { surface, eye, pose })
}

// The start of a file, read piece by piece.
struct Header<'a> {
    bytes: &'a dyn Bytes,
    left: usize,
}

impl<'a> Header<'a> {
    fn read(bytes: &'a dyn Bytes) -> Result<Option<Described>> {
        bytes.seek(0);
        let mut header = Self { bytes, left: LARGEST_HEADER };
        let Some(start) = header.take(8)? else { return Ok(None) };
        if start.starts_with(&WEBM) { webm::read(header, &start) } else { mp4::read(header, &start) }
    }

    // Nothing if the file ends before that, or if it's too much.
    fn take(&mut self, count: usize) -> Result<Option<Vec<u8>>> {
        if count > self.left {
            return Ok(None);
        }
        self.left -= count;
        let mut taken = vec![0; count];
        let mut filled = 0;
        while filled < count {
            match self.bytes.read(&mut taken[filled..])? {
                0 => return Ok(None),
                read => filled += read,
            }
        }
        Ok(Some(taken))
    }

    fn skip(&mut self, count: u64) -> Result<bool> {
        let Ok(count) = usize::try_from(count) else { return Ok(false) };
        Ok(self.take(count)?.is_some())
    }
}

fn big_endian(bytes: &[u8]) -> Option<u32> {
    Some(u32::from_be_bytes(bytes.get(..4)?.try_into().ok()?))
}
