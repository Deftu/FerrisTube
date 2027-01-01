use std::io::{Error, Result};
use std::process::{Command, Stdio};

// macOS's own, by their full paths, so that nobody else's are started.
pub const CODESIGN: &str = "/usr/bin/codesign";
pub const DITTO: &str = "/usr/bin/ditto";
pub const HDIUTIL: &str = "/usr/bin/hdiutil";
pub const OPEN: &str = "/usr/bin/open";
pub const PLUTIL: &str = "/usr/bin/plutil";

pub fn run(command: &mut Command) -> Result<()> {
    read(command).map(drop)
}

// What it prints, or what it complains about.
pub fn read(command: &mut Command) -> Result<String> {
    let answer = command.stdin(Stdio::null()).output()?;
    if !answer.status.success() {
        let program = command.get_program().to_string_lossy();
        let complaint = String::from_utf8_lossy(&answer.stderr);
        return Err(Error::other(format!("{program}: {}, {}", answer.status, complaint.trim())));
    }
    Ok(String::from_utf8_lossy(&answer.stdout).trim().to_owned())
}
