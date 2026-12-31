use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail};
use iroh::endpoint::{RecvStream, SendStream};
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::playback::millis;

// A full queue takes about half of it.
// Clocks that are closer than this count as the same.
const CLOCK: i64 = 60 * 1000;
const MAX_SIZE: usize = 16 * 1024;

#[derive(Debug, PartialEq, Eq)]
pub enum ReadProblem {
    TooLarge,
    Ended,
}

// How far the clock that says `theirs` is ahead of this one.
pub fn clock_ahead(theirs: u64) -> i64 {
    let ahead = i64::try_from(theirs).unwrap_or(i64::MAX).saturating_sub_unsigned(unix_millis());
    if theirs == 0 || ahead.saturating_abs() < CLOCK { 0 } else { ahead }
}

pub fn unix_seconds() -> u64 {
    unix_millis() / 1000
}

pub async fn write(stream: &mut SendStream, message: &impl Serialize) -> Result<()> {
    let mut frame = vec![0; 4];
    serde_json::to_writer(&mut frame, message)?;
    let size = frame.len() - 4;
    if size > MAX_SIZE {
        bail!("a message is too large to send");
    }
    let size = u32::try_from(size).context("a message is too large to send")?;
    frame[..4].copy_from_slice(&size.to_be_bytes());
    stream.write_all(&frame).await?;
    Ok(())
}

// Leaves the message in `buffer`.
pub async fn read(stream: &mut RecvStream, buffer: &mut Vec<u8>) -> Result<(), ReadProblem> {
    let mut size = [0; 4];
    stream.read_exact(&mut size).await.map_err(|_| ReadProblem::Ended)?;
    let size = usize::try_from(u32::from_be_bytes(size)).map_err(|_| ReadProblem::TooLarge)?;
    if size > MAX_SIZE {
        return Err(ReadProblem::TooLarge);
    }
    buffer.resize(size, 0);
    stream.read_exact(buffer).await.map_err(|_| ReadProblem::Ended)
}

pub async fn read_as<T: DeserializeOwned>(stream: &mut RecvStream) -> Result<T> {
    let mut buffer = Vec::new();
    if let Err(problem) = read(stream, &mut buffer).await {
        bail!("nothing to read: {problem:?}");
    }
    Ok(serde_json::from_slice(&buffer)?)
}

pub fn unix_millis() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, millis)
}
