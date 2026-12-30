use std::io::Read;

use ferristube_video_sys::Mesh;
use flate2::read::DeflateDecoder;

use super::big_endian;
use super::mp4::boxes;

// The flags, and a checksum that nobody writes for a file that arrived damaged.
const BEFORE_ENCODING: usize = 8;
// Two meshes of the largest size are smaller.
const LARGEST: u64 = 4 << 20;
const MOST_COORDINATES: u32 = 10_000;
const MOST_CORNERS: u32 = 32_000;
const MOST_INDICES: u32 = 128_000;
const MOST_LISTS: u32 = 1_000;

// As Google's "Spherical Video V2" describes them. Nothing if they are damaged or too large.
pub fn read_meshes(content: &[u8]) -> Option<Vec<Mesh>> {
    if *content.first()? != 0 {
        return None;
    }
    let (encoding, content) = content.get(BEFORE_ENCODING..)?.split_first_chunk::<4>()?;
    let mut unpacked = Vec::new();
    let content = match encoding {
        b"raw " => content,
        b"dfl8" => {
            DeflateDecoder::new(content).take(LARGEST).read_to_end(&mut unpacked).ok()?;
            &unpacked
        }
        _ => return None,
    };
    let meshes: Option<Vec<_>> =
        boxes(content).filter(|(kind, _)| *kind == b"mesh").take(2).map(|(_, content)| read_mesh(content)).collect();
    meshes.filter(|meshes| !meshes.is_empty())
}

fn read_mesh(content: &[u8]) -> Option<Mesh> {
    let mut bits = Bits { content, at: 0 };
    let count = bits.count(MOST_COORDINATES)?;
    let coordinates: Vec<f32> = (0..count).map(|_| bits.float()).collect::<Option<_>>()?;

    let count = bits.count(MOST_CORNERS)?;
    let size = size_of_difference(coordinates.len());
    let mut last = [0_i64; 5];
    let mut corners = Vec::with_capacity(count as usize);
    for _ in 0..count {
        let mut corner = [0.0; 5];
        for (value, last) in corner.iter_mut().zip(&mut last) {
            *last += bits.difference(size)?;
            *value = *coordinates.get(usize::try_from(*last).ok()?)?;
        }
        // The file counts from the bottom.
        corner[4] = 1.0 - corner[4];
        corners.push(corner);
    }
    bits.align();

    let size = size_of_difference(corners.len());
    let mut indices = Vec::new();
    for _ in 0..bits.count(MOST_LISTS)? {
        let (texture, kind) = (bits.take(8)?, bits.take(8)?);
        let mut last = 0_i64;
        let mut list = Vec::new();
        for _ in 0..bits.count(MOST_INDICES)? {
            last += bits.difference(size)?;
            list.push(u32::try_from(last).ok().filter(|&index| (index as usize) < corners.len())?);
        }
        bits.align();
        // Only the video itself is a texture so far.
        if texture == 0 {
            add_triangles(&list, kind, &mut indices)?;
        }
        if indices.len() > 3 * MOST_INDICES as usize {
            return None;
        }
    }
    (!indices.is_empty()).then(|| Mesh { corners: corners.into(), indices: indices.into() })
}

fn add_triangles(list: &[u32], kind: u32, indices: &mut Vec<u32>) -> Option<()> {
    match kind {
        0 => indices.extend(list.as_chunks::<3>().0.iter().flatten()),
        // Both sides of a triangle are drawn, so its direction doesn't matter.
        1 => indices.extend(list.windows(3).flatten()),
        2 => {
            let (first, rest) = list.split_first()?;
            indices.extend(rest.windows(2).flat_map(|pair| [*first, pair[0], pair[1]]));
        }
        _ => return None,
    }
    Some(())
}

// In bits, for places in a list this long.
fn size_of_difference(length: usize) -> u32 {
    usize::BITS - (2 * length.max(1) - 1).leading_zeros()
}

struct Bits<'a> {
    content: &'a [u8],
    at: usize,
}

impl Bits<'_> {
    // Up to 32.
    fn take(&mut self, count: u32) -> Option<u32> {
        let mut value = 0;
        let mut left = count;
        while left > 0 {
            let byte = u32::from(*self.content.get(self.at / 8)?);
            let unread = 8 - (self.at % 8) as u32;
            let taken = unread.min(left);
            value = value << taken | byte >> (unread - taken) & ((1 << taken) - 1);
            self.at += taken as usize;
            left -= taken;
        }
        Some(value)
    }

    fn count(&mut self, most: u32) -> Option<u32> {
        self.take(32).filter(|&count| count <= most)
    }

    fn float(&mut self) -> Option<f32> {
        let value = f32::from_bits(big_endian(self.content.get(self.at / 8..)?)?);
        self.at += 32;
        value.is_finite().then_some(value)
    }

    fn difference(&mut self, size: u32) -> Option<i64> {
        let value = i64::from(self.take(size)?);
        Some(if value & 1 == 0 { value >> 1 } else { -((value + 1) >> 1) })
    }

    fn align(&mut self) {
        self.at = self.at.next_multiple_of(8);
    }
}
