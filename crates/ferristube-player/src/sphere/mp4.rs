use anyhow::Result;
use ferristube_video_sys::Pose;

use super::mesh::read_meshes;
use super::{Described, Header, LEFT_HALF, Projection, UPPER_HALF, WHOLE, big_endian};

// What comes before the boxes in the description of the pictures, and in the list of descriptions.
const BEFORE_BOXES: usize = 78;
const BEFORE_DESCRIPTIONS: usize = 8;
const FLAGS: usize = 4;

pub fn read(mut header: Header, start: &[u8]) -> Result<Option<Described>> {
    let mut start = start.to_vec();
    loop {
        let (Some(size), Some(kind)) = (big_endian(&start), start.get(4..8)) else { return Ok(None) };
        let mut size = u64::from(size);
        let mut taken = 8;
        if size == 1 {
            let Some(large) = header.take(8)? else { return Ok(None) };
            size = large.iter().fold(0, |size, &byte| size << 8 | u64::from(byte));
            taken = 16;
        }
        // Without a size, it goes on to the end of the file.
        let Some(size) = size.checked_sub(taken) else { return Ok(None) };
        match kind {
            b"moov" => {
                let Some(content) = usize::try_from(size).ok().map(|size| header.take(size)).transpose()? else {
                    return Ok(None);
                };
                return Ok(content.as_deref().and_then(read_tracks));
            }
            b"mdat" => return Ok(None),
            _ if !header.skip(size)? => return Ok(None),
            _ => {}
        }
        let Some(next) = header.take(8)? else { return Ok(None) };
        start = next;
    }
}

fn read_tracks(content: &[u8]) -> Option<Described> {
    boxes(content).filter(|(kind, _)| *kind == b"trak").find_map(|(_, track)| {
        let inner = |content, kind| boxes(content).find(|(found, _)| *found == kind).map(|(_, content)| content);
        let table = [b"mdia", b"minf", b"stbl", b"stsd"].into_iter().try_fold(track, inner)?;
        let (_, description) = boxes(table.get(BEFORE_DESCRIPTIONS..)?).next()?;
        read_description(description.get(BEFORE_BOXES..)?)
    })
}

fn read_description(content: &[u8]) -> Option<Described> {
    let mut described = Described::default();
    for (kind, content) in boxes(content) {
        match kind {
            b"st3d" => {
                described.eye = match content.get(FLAGS)? {
                    0 | 3 => Some(WHOLE),
                    1 => Some(UPPER_HALF),
                    2 => Some(LEFT_HALF),
                    _ => None,
                }
            }
            b"sv3d" => {
                for (_, content) in boxes(content).filter(|(kind, _)| *kind == b"proj") {
                    read_projection(content, &mut described);
                }
            }
            _ => {}
        }
    }
    (described.eye.is_some() || described.projection.is_some()).then_some(described)
}

// Also what some WebM files have in place of a shape.
pub fn read_projection(content: &[u8], described: &mut Described) {
    for (kind, content) in boxes(content) {
        match kind {
            b"prhd" => {
                let angle =
                    |index: usize| big_endian(content.get(FLAGS + 4 * index..)?).map(|it| it as i32 as f32 / 65536.0);
                if let (Some(yaw), Some(pitch), Some(roll)) = (angle(0), angle(1), angle(2)) {
                    described.pose = Pose::new(yaw, pitch, roll);
                }
            }
            b"equi" => described.projection = Some(read_globe(content).unwrap_or(Projection::Unknown)),
            b"mshp" | b"ytmp" => {
                described.projection = Some(read_meshes(content).map_or(Projection::Unknown, Projection::Mesh));
            }
            b"cbmp" => described.projection = Some(Projection::Unknown),
            _ => {}
        }
    }
}

pub fn read_globe(content: &[u8]) -> Option<Projection> {
    let cut = |index: usize| {
        big_endian(content.get(FLAGS + 4 * index..)?).map(|it| (f64::from(it) / 2.0_f64.powi(32)) as f32)
    };
    let (top, bottom, left, right) = (cut(0)?, cut(1)?, cut(2)?, cut(3)?);
    let (width, height) = (1.0 - left - right, 1.0 - top - bottom);
    (width > 0.0 && height > 0.0).then_some(Projection::Globe { covers: [left, top, width, height] })
}

// Ends at the first box that is damaged.
pub fn boxes(mut content: &[u8]) -> impl Iterator<Item = (&[u8; 4], &[u8])> {
    std::iter::from_fn(move || {
        let size = big_endian(content)? as usize;
        let kind = content.get(4..8)?.try_into().ok()?;
        let inner = content.get(8..size)?;
        content = &content[size..];
        Some((kind, inner))
    })
}
