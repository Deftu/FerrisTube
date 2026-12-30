use std::cell::Cell;

use crate::ferristube::extension::{clock, log, playing};

thread_local! {
    static STATE: Cell<u64> = const { Cell::new(0) };
}

// Xorshift: good enough to pick something, and never for a secret.
pub fn below(most: usize) -> usize {
    let mut state = STATE.get();
    if state == 0 {
        state = clock::now() | 1;
    }
    state ^= state << 13;
    state ^= state >> 7;
    state ^= state << 17;
    STATE.set(state);
    (state % most.max(1) as u64) as usize
}

pub fn press(text: &str) {
    let chapters = playing::chapters();
    if text == "surprise" && !chapters.is_empty() {
        log::write(&format!("How about \"{}\"?", chapters[below(chapters.len())].title));
    }
}
