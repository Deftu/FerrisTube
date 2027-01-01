// Somebody who steps through the app stops it on purpose.
#[cfg(windows)]
pub fn is_debugged() -> bool {
    use windows::Win32::System::Diagnostics::Debug::IsDebuggerPresent;
    // SAFETY: it has no conditions.
    unsafe { IsDebuggerPresent() }.as_bool()
}

#[cfg(any(target_os = "linux", target_os = "android"))]
pub fn is_debugged() -> bool {
    let about = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let tracer = about.lines().find_map(|line| line.strip_prefix("TracerPid:"));
    tracer.is_some_and(|tracer| tracer.trim() != "0")
}

#[cfg(target_os = "macos")]
pub fn is_debugged() -> bool {
    use std::mem::{size_of, zeroed};

    const TRACED: u32 = 2;
    // SAFETY: numbers and letters can all be zero, and the call writes at most as much as it's told.
    unsafe {
        let mut about: libc::proc_bsdinfo = zeroed();
        let size = size_of::<libc::proc_bsdinfo>() as i32;
        let place = (&raw mut about).cast();
        libc::proc_pidinfo(libc::getpid(), libc::PROC_PIDTBSDINFO, 0, place, size) == size
            && about.pbi_flags & TRACED != 0
    }
}

#[cfg(target_os = "ios")]
pub fn is_debugged() -> bool {
    false
}
