use anyhow::{Context, Result, ensure};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde::Deserialize;
use sha2::{Digest, Sha512};

const CHALLENGE: usize = 16;
// A few seconds of work at most. The service asks for far less.
const HARDEST: u32 = 22;

// Work that the service asks for before it takes a vote, to keep bots away.
#[derive(Deserialize)]
pub struct Puzzle {
    challenge: String,
    difficulty: u32,
}

impl Puzzle {
    // Takes a while. Nothing if there is no solution to be found, which happens now and then.
    pub fn solve(&self) -> Result<Option<String>> {
        ensure!(self.difficulty <= HARDEST, "the puzzle is too hard");
        let challenge = STANDARD.decode(&self.challenge).context("the puzzle is damaged")?;
        ensure!(challenge.len() == CHALLENGE, "the puzzle is damaged");
        let mut attempt = [0; 4 + CHALLENGE];
        attempt[4..].copy_from_slice(&challenge);
        for counter in 0..3 << self.difficulty {
            attempt[..4].copy_from_slice(&u32::to_le_bytes(counter));
            let hash = Sha512::digest(attempt);
            let start = hash.iter().take(4).fold(0, |start, byte| start << 8 | u32::from(*byte));
            if start.leading_zeros() >= self.difficulty {
                return Ok(Some(STANDARD.encode(&attempt[..4])));
            }
        }
        Ok(None)
    }
}
