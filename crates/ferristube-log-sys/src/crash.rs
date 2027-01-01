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
