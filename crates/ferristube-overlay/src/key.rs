use rand::Rng;
use rand::distr::Alphanumeric;

// Far too many to guess.
const LENGTH: usize = 43;

// A part of the address, which nobody else knows.
pub fn new_key() -> String {
    letters(LENGTH)
}

pub fn letters(count: usize) -> String {
    rand::rng().sample_iter(Alphanumeric).take(count).map(char::from).collect()
}
