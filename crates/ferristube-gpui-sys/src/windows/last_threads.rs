use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
};
use windows::Win32::System::Threading::{
    GetCurrentProcessId, OpenThread, SetThreadPriority, THREAD_PRIORITY_NORMAL, THREAD_SET_LIMITED_INFORMATION,
};
use windows::core::{Owned, Result};

const NORMAL: i32 = 8;

// To be called last. Windows only lets a program go once each of its threads has run again, and NVIDIA's driver has some with
// the lowest priority. On a busy computer their turn can take half a minute, in which nobody can replace the program's files.
pub fn hurry_last_threads() -> Result<()> {
    let mut thread = THREADENTRY32 { dwSize: size_of::<THREADENTRY32>() as u32, ..Default::default() };
    // SAFETY: the list and each thread are closed at the end, and `thread` has its size. A thread that is gone by now can't be
    // opened.
    unsafe {
        let all: Owned<HANDLE> = Owned::new(CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0)?);
        let mut next = Thread32First(*all, &mut thread);
        while next.is_ok() {
            if thread.th32OwnerProcessID == GetCurrentProcessId()
                && thread.tpBasePri < NORMAL
                && let Ok(slow) = OpenThread(THREAD_SET_LIMITED_INFORMATION, false, thread.th32ThreadID)
            {
                let slow = Owned::new(slow);
                let _ = SetThreadPriority(*slow, THREAD_PRIORITY_NORMAL);
            }
            next = Thread32Next(*all, &mut thread);
        }
    }
    Ok(())
}
