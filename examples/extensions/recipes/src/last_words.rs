use std::panic::set_hook;

use crate::ferristube::extension::{log, store};

const KEY: &str = "last-words";

// Call it first in `start`.
pub fn remember_panics() {
    if let Some(words) = store::get(KEY) {
        log::write(&format!("Before the restart: {words}"));
        store::remove(KEY);
    }
    set_hook(Box::new(|panic| {
        let words = panic.to_string();
        log::write(&words);
        // The log goes away when FerrisTube turns the extension off. The store stays.
        let _ = store::set(KEY, &words);
    }));
}
