use std::str;

use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, from_str};

use crate::message::Message;

pub const LONGEST: usize = 512 << 10;
const LONGEST_COUNT: usize = 8;

// Takes apart what YouTube sends while the connection is open: a number, a new line, and that many letters of JSON.
#[derive(Default)]
pub struct Frames {
    buffer: Vec<u8>,
}

impl Frames {
    pub fn push(&mut self, part: &[u8]) -> Result<()> {
        ensure!(self.buffer.len() + part.len() <= LONGEST + LONGEST_COUNT, "a message is too long");
        self.buffer.extend_from_slice(part);
        Ok(())
    }

    // Nothing until the rest of it is there.
    pub fn next(&mut self) -> Result<Option<Vec<Message>>> {
        let blank = self.buffer.iter().take_while(|byte| byte.is_ascii_whitespace()).count();
        self.buffer.drain(..blank);
        let Some(line) = self.buffer.iter().position(|&byte| byte == b'\n') else {
            ensure!(self.buffer.len() <= LONGEST_COUNT, "a message has no length");
            return Ok(None);
        };
        let count = str::from_utf8(&self.buffer[..line])?.trim();
        let count: usize = count.parse().context("the length of a message")?;
        ensure!(count <= LONGEST, "a message is too long");
        let rest = &self.buffer[line + 1..];
        let Some(length) = bytes_of(rest, count)? else { return Ok(None) };
        let messages: Vec<Value> = from_str(str::from_utf8(&rest[..length])?).context("a message")?;
        self.buffer.drain(..line + 1 + length);
        Ok(Some(messages.into_iter().filter_map(Message::read).collect()))
    }
}

// The length counts as JavaScript does, where some letters are two.
fn bytes_of(text: &[u8], count: usize) -> Result<Option<usize>> {
    // A letter never takes fewer bytes than it counts.
    if text.len() < count {
        return Ok(None);
    }
    let text = match str::from_utf8(text) {
        Ok(text) => text,
        Err(error) if error.error_len().is_none() => str::from_utf8(&text[..error.valid_up_to()])?,
        Err(error) => return Err(error.into()),
    };
    let mut counted = 0;
    for (at, letter) in text.char_indices() {
        if counted == count {
            return Ok(Some(at));
        }
        counted += letter.len_utf16();
        if counted > count {
            bail!("a message ends within a letter");
        }
    }
    Ok((counted == count).then_some(text.len()))
}
