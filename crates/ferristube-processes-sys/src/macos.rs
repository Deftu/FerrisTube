use std::ptr::null_mut;

use anyhow::{Result, ensure};

pub const IS_SUPPORTED: bool = true;

// Programs that start while the others are counted.
const SPARE: usize = 64;
const LONGEST_NAME: usize = 256;

pub fn is_running(names: &[&str]) -> Result<bool> {
    // SAFETY: without a buffer, it only tells how many there are.
    let count = unsafe { libc::proc_listallpids(null_mut(), 0) };
    ensure!(count > 0, "the system doesn't list its programs");
    let mut processes = vec![0_i32; count as usize + SPARE];
    let size = size_of_val(processes.as_slice());
    // SAFETY: the buffer is as large as stated, and outlives the call.
    let count = unsafe { libc::proc_listallpids(processes.as_mut_ptr().cast(), size as i32) };
    ensure!(count > 0, "the system doesn't list its programs");
    let mut name = [0_u8; LONGEST_NAME];
    for process in processes.into_iter().take(count as usize) {
        // SAFETY: as above. One that has just ended has no name.
        let length = unsafe { libc::proc_name(process, name.as_mut_ptr().cast(), name.len() as u32) };
        let running = name.get(..length.max(0) as usize).unwrap_or_default();
        if names.iter().any(|name| name.as_bytes().eq_ignore_ascii_case(running)) {
            return Ok(true);
        }
    }
    Ok(false)
}
