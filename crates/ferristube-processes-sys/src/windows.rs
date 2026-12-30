use anyhow::{Context, Result};
use windows::Win32::Foundation::{ERROR_NO_MORE_FILES, HANDLE};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::core::Owned;

pub const IS_SUPPORTED: bool = true;

// Reads nothing but the file names of the processes.
pub fn is_running(names: &[&str]) -> Result<bool> {
    // SAFETY: It takes no pointers. The handle belongs to nobody else, so `Owned` may close it.
    let snapshot: Owned<HANDLE> = unsafe { Owned::new(CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)?) };
    let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
    // SAFETY: The snapshot is open, and `entry` is a valid entry that knows its size.
    let mut next = unsafe { Process32FirstW(*snapshot, &raw mut entry) };
    while next.is_ok() {
        if names.iter().any(|name| is_name(&entry.szExeFile, name)) {
            return Ok(true);
        }
        // SAFETY: As above.
        next = unsafe { Process32NextW(*snapshot, &raw mut entry) };
    }
    match next {
        Err(error) if error.code() != ERROR_NO_MORE_FILES.to_hresult() => Err(error).context("listing the programs"),
        _ => Ok(false),
    }
}

// Windows doesn't care about the case of file names.
fn is_name(file: &[u16], name: &str) -> bool {
    let lower = |unit: u16| u8::try_from(unit).map_or(unit, |byte| byte.to_ascii_lowercase().into());
    let file = file.iter().copied().take_while(|unit| *unit != 0);
    file.map(lower).eq(name.encode_utf16().map(lower))
}
