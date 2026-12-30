use anyhow::Result;
use ferristube_video_sys::Pose;

use super::mesh::read_meshes;
use super::mp4::{boxes, read_globe, read_projection};
use super::{Described, Header, LEFT_HALF, Projection, UPPER_HALF, WHOLE};

const SEGMENT: u32 = 0x1853_8067;
const TRACKS: u32 = 0x1654_ae6b;
const CLUSTER: u32 = 0x1f43_b675;
const TRACK: u32 = 0xae;
const VIDEO: u32 = 0xe0;
const STEREO_MODE: u32 = 0x53b8;
const PROJECTION: u32 = 0x7670;
const PROJECTION_TYPE: u32 = 0x7671;
const PROJECTION_PRIVATE: u32 = 0x7672;
const POSE_YAW: u32 = 0x7673;
const POSE_PITCH: u32 = 0x7674;
const POSE_ROLL: u32 = 0x7675;

pub fn read(mut header: Header, start: &[u8]) -> Result<Option<Described>> {
    // `start` is the name of the first element and at least one byte of its size.
    let mut ahead = start.to_vec();
    loop {
        let Some(id) = number(&mut header, &mut ahead, true)? else { return Ok(None) };
        let Some(size) = number(&mut header, &mut ahead, false)? else { return Ok(None) };
        match id as u32 {
            // Its content follows, whatever size it has.
            SEGMENT => {}
            CLUSTER => return Ok(None),
            id => {
                let Ok(size) = usize::try_from(size) else { return Ok(None) };
                let mut content = ahead.drain(..size.min(ahead.len())).collect::<Vec<_>>();
                let Some(rest) = header.take(size - content.len())? else { return Ok(None) };
                if id == TRACKS {
                    content.extend(rest);
                    return Ok(read_tracks(&content));
                }
            }
        }
    }
}

// The length of a number is in its first byte. A name keeps the bit that says so.
fn number(header: &mut Header, ahead: &mut Vec<u8>, is_name: bool) -> Result<Option<u64>> {
    if ahead.is_empty() {
        let Some(byte) = header.take(1)? else { return Ok(None) };
        ahead.extend(byte);
    }
    let length = length(ahead[0]);
    if length > 8 {
        return Ok(None);
    }
    if ahead.len() < length {
        let Some(rest) = header.take(length - ahead.len())? else { return Ok(None) };
        ahead.extend(rest);
    }
    let bytes: Vec<u8> = ahead.drain(..length).collect();
    Ok(Some(value(&bytes, is_name)))
}

fn length(first: u8) -> usize {
    first.leading_zeros() as usize + 1
}

fn value(bytes: &[u8], is_name: bool) -> u64 {
    let all = bytes.iter().fold(0, |value, &byte| value << 8 | u64::from(byte));
    if is_name { all } else { all & ((1 << (7 * bytes.len())) - 1) }
}

fn read_tracks(content: &[u8]) -> Option<Described> {
    let of_kind = |content, kind| elements(content).filter(move |(id, _)| *id == kind).map(|(_, content)| content);
    of_kind(content, TRACK).flat_map(|track| of_kind(track, VIDEO)).find_map(read_video)
}

fn read_video(content: &[u8]) -> Option<Described> {
    let mut described = Described::default();
    for (id, content) in elements(content) {
        match id {
            STEREO_MODE => {
                described.eye = match value(content.get(..content.len().min(8))?, true) {
                    0 | 15 => Some(WHOLE),
                    1 => Some(LEFT_HALF),
                    3 => Some(UPPER_HALF),
                    _ => None,
                }
            }
            PROJECTION => read_shape(content, &mut described),
            _ => {}
        }
    }
    (described.eye.is_some() || described.projection.is_some()).then_some(described)
}

fn read_shape(content: &[u8], described: &mut Described) {
    let find = |wanted| elements(content).find(|(id, _)| *id == wanted).map(|(_, content)| content);
    let angle = |id| find(id).and_then(float).unwrap_or(0.0);
    described.pose = Pose::new(angle(POSE_YAW), angle(POSE_PITCH), angle(POSE_ROLL));
    let private = find(PROJECTION_PRIVATE).unwrap_or_default();
    // Early files have the box of an MP4 file here.
    if let Some((_, content)) = boxes(private).next().filter(|(kind, _)| *kind == b"proj") {
        return read_projection(content, described);
    }
    let kind = find(PROJECTION_TYPE).map_or(0, |kind| kind.iter().fold(0_u8, |_, &byte| byte));
    described.projection = match kind {
        // An ordinary, flat video, which YouTube wouldn't have called one that goes all around.
        0 => None,
        1 if private.is_empty() => Some(Projection::Globe { covers: WHOLE }),
        1 => Some(read_globe(private).unwrap_or(Projection::Unknown)),
        3 => Some(read_meshes(private).map_or(Projection::Unknown, Projection::Mesh)),
        _ => Some(Projection::Unknown),
    };
}

fn float(content: &[u8]) -> Option<f32> {
    let value = match content.len() {
        4 => f32::from_be_bytes(content.try_into().ok()?),
        8 => f64::from_be_bytes(content.try_into().ok()?) as f32,
        _ => return None,
    };
    value.is_finite().then_some(value)
}

// Ends at the first element that is damaged.
fn elements(mut content: &[u8]) -> impl Iterator<Item = (u32, &[u8])> {
    std::iter::from_fn(move || {
        let id_length = length(*content.first()?);
        let id = value(content.get(..id_length).filter(|_| id_length <= 4)?, true) as u32;
        let rest = &content[id_length..];
        let size_length = length(*rest.first()?);
        let size = value(rest.get(..size_length).filter(|_| size_length <= 8)?, false);
        let start = size_length;
        let end = start.checked_add(usize::try_from(size).ok()?)?;
        let inner = rest.get(start..end)?;
        content = &rest[end..];
        Some((id, inner))
    })
}
