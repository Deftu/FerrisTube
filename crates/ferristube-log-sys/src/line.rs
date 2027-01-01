use std::fmt::{Result, Write};

use jiff::Timestamp;

// Room for one line. Takes no memory from the system, which may be what is broken. What doesn't fit is left out.
pub struct Line {
    bytes: [u8; 480],
    len: usize,
}

impl Line {
    pub const fn new() -> Self {
        Self { bytes: [0; 480], len: 0 }
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes[..self.len]
    }
}

impl Write for Line {
    fn write_str(&mut self, text: &str) -> Result {
        let room = &mut self.bytes[self.len..];
        let count = text.len().min(room.len());
        room[..count].copy_from_slice(&text.as_bytes()[..count]);
        self.len += count;
        Ok(())
    }
}

// The time without its fractions. The system's time zone would have to be read from a file.
pub fn seconds() -> Timestamp {
    Timestamp::from_second(Timestamp::now().as_second()).unwrap_or_default()
}
