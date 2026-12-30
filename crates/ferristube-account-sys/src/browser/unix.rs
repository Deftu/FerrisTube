use std::io::Error;
use std::os::fd::AsRawFd;
use std::os::unix::process::CommandExt;
use std::process::Command;

use anyhow::Result;
use libc::{F_DUPFD_CLOEXEC, dup2, fcntl};

// Chromium reads questions from the one and writes answers to the other.
const THEIR_INPUT: i32 = 3;
const THEIR_OUTPUT: i32 = 4;
const OUT_OF_THE_WAY: i32 = 10;

pub fn pass_pipes(browser: &mut Command, input: &impl AsRawFd, output: &impl AsRawFd) -> Result<()> {
    let (input, output) = (input.as_raw_fd(), output.as_raw_fd());
    let place = move || {
        // SAFETY: these only change the new process's own numbers, and may be called before it starts the program.
        unsafe {
            // Ours can have the numbers that the browser wants.
            let input = fcntl(input, F_DUPFD_CLOEXEC, OUT_OF_THE_WAY);
            let output = fcntl(output, F_DUPFD_CLOEXEC, OUT_OF_THE_WAY);
            if input < 0 || output < 0 || dup2(input, THEIR_INPUT) < 0 || dup2(output, THEIR_OUTPUT) < 0 {
                return Err(Error::last_os_error());
            }
        }
        Ok(())
    };
    // SAFETY: it only makes system calls, and takes no memory and no locks.
    unsafe { browser.pre_exec(place) };
    Ok(())
}
