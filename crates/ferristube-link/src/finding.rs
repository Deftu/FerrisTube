use std::iter::repeat_with;

use blake3::{derive_key, keyed_hash};
use data_encoding::BASE32_NOPAD;
use iroh::EndpointId;
use rand::seq::SliceRandom;

use crate::engine::MAX_DEVICES;
use crate::neighbourhood::Neighbour;
use crate::store::SavedDevice;

const ROUND: &str = "r";
const MARKS: &str = "m";
const MARK: usize = 8;
// The rest are made up, as their number would say how many devices somebody has.
const MARKS_SAID: usize = MAX_DEVICES;

// How paired devices find each other again at a new address. Each one says a mark for every other one, and
// only that device can tell what the mark means. They are different every time, so nobody can follow a device by them.
pub fn facts<'a>(own: EndpointId, paired: impl Iterator<Item = &'a SavedDevice>) -> Vec<(&'static str, String)> {
    let round: [u8; 16] = rand::random();
    let made_up = repeat_with(rand::random::<[u8; MARK]>);
    let mut marks: Vec<_> =
        paired.map(|device| mark(&device.finding, &round, own)).chain(made_up).take(MARKS_SAID).collect();
    marks.shuffle(&mut rand::rng());
    let marks = marks.concat();
    vec![(ROUND, BASE32_NOPAD.encode(&round)), (MARKS, BASE32_NOPAD.encode(&marks))]
}

pub struct Marks {
    round: Vec<u8>,
    marks: Vec<u8>,
}

impl Marks {
    pub fn of(neighbour: &Neighbour) -> Option<Self> {
        let read = |name| BASE32_NOPAD.decode(neighbour.facts.get(name)?.as_bytes()).ok();
        Some(Self { round: read(ROUND)?, marks: read(MARKS)? })
    }

    pub fn are_from(&self, device: &SavedDevice) -> bool {
        let wanted = mark(&device.finding, &self.round, device.id);
        self.marks.as_chunks::<MARK>().0.contains(&wanted)
    }
}

fn mark(secret: &[u8; 32], round: &[u8], by: EndpointId) -> [u8; MARK] {
    let hash = keyed_hash(&derive_key("ferristube link 1 mark", secret), &[round, by.as_bytes()].concat());
    *hash.as_bytes().first_chunk().expect("a hash has 32 bytes")
}
