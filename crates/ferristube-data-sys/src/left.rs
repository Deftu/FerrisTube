use std::io::{Error, ErrorKind};
use std::path::PathBuf;

// Something that is still there after deleting, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Left {
    pub what: Thing,
    pub bytes: u64,
    // Files, or whole videos for a folder of those.
    pub count: u32,
    pub why: Why,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Thing {
    // What `count` and `bytes` are about is this, or in it.
    Path(PathBuf),
    // In the system's credential store, with the keys and the paired devices.
    SignIns,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Why {
    // Another program has it open.
    Open,
    DriveMissing,
    // The system doesn't allow it.
    Refused,
    // It's a link to this place, and nothing is deleted through a link.
    LeadsElsewhere(PathBuf),
    // The app doesn't make such files, so somebody has put it there.
    NotOurs,
    Other,
}

impl Why {
    pub fn of(error: &Error) -> Self {
        // Windows: in use, a part is locked, mapped into memory.
        const IN_USE: [i32; 3] = [32, 33, 1224];
        let is_open = cfg!(windows) && error.raw_os_error().is_some_and(|code| IN_USE.contains(&code));
        match error.kind() {
            _ if is_open => Self::Open,
            ErrorKind::ResourceBusy | ErrorKind::ExecutableFileBusy => Self::Open,
            // Something new is in it, so somebody writes there.
            ErrorKind::DirectoryNotEmpty => Self::Open,
            ErrorKind::PermissionDenied | ErrorKind::ReadOnlyFilesystem => Self::Refused,
            _ => Self::Other,
        }
    }
}
