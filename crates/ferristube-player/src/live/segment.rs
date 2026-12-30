use std::sync::Arc;

use anyhow::{Result, bail};
use parking_lot::Mutex;

use crate::demux::Bytes;

const MARKS_WITHIN: usize = 8 << 10;
const LAST_MARK: &[u8] = b"Stream-Finished: T";

// A piece of a track with its own header, so it can be read without the others.
pub struct Segment {
    pub number: u64,
    pub data: Vec<u8>,
}

impl Segment {
    // YouTube says so in the text headers that it puts into the segment.
    pub fn is_last(&self) -> bool {
        let marks = &self.data[..self.data.len().min(MARKS_WITHIN)];
        marks.windows(LAST_MARK.len()).any(|part| part == LAST_MARK)
    }
}

pub struct SegmentReader {
    segment: Arc<Segment>,
    position: Mutex<u64>,
}

impl SegmentReader {
    pub fn new(segment: Arc<Segment>) -> Self {
        Self { segment, position: Mutex::new(0) }
    }
}

impl Bytes for SegmentReader {
    fn read(&self, out: &mut [u8]) -> Result<usize> {
        let mut position = self.position.lock();
        let Some(rest) = self.segment.data.get(*position as usize..) else { bail!("read past the segment") };
        let count = rest.len().min(out.len());
        out[..count].copy_from_slice(&rest[..count]);
        *position += count as u64;
        Ok(count)
    }

    fn seek(&self, position: u64) {
        *self.position.lock() = position.min(self.segment.data.len() as u64);
    }

    fn position(&self) -> u64 {
        *self.position.lock()
    }

    fn size(&self) -> Result<u64> {
        Ok(self.segment.data.len() as u64)
    }

    fn set_duration(&self, _: f64) {}

    fn is_interrupted(&self) -> bool {
        false
    }

    fn failure(&self) -> Option<String> {
        None
    }
}
