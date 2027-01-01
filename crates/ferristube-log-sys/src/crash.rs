#[cfg(all(unix, not(target_os = "android")))]
mod modules;
#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

#[cfg(unix)]
use self::unix as system;
#[cfg(windows)]
use self::windows as system;

use std::fs::File;

// A crash of native code goes into this file, which has to be open for appending. It takes the place of the one before.
// On Android, the system keeps that itself: see `last_end`.
pub fn catch_crashes(file: File) {
    system::keep(file);
    system::watch();
}

// Closes the file.
pub fn let_go() {
    system::close();
}

// Right into that file, past everything that waits. False without one.
pub fn write_now(bytes: &[u8]) -> bool {
    system::write(bytes)
}

// Which library an address of code is in, and where there. With the symbols of that build, it tells the line.
pub fn place_of(address: usize) -> Option<(String, usize)> {
    system::place_of(address)
}

// For `main_thread_frames`, on that thread.
pub fn remember_main_thread() {
    #[cfg(windows)]
    system::remember_main_thread();
}

// What the main thread is in the middle of, as addresses of code. Nothing where a thread can't look at another one.
pub fn main_thread_frames() -> Vec<usize> {
    #[cfg(windows)]
    return system::main_thread_frames();
    #[cfg(not(windows))]
    Vec::new()
}
