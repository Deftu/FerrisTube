use std::env::var_os;
use std::path::{Path, PathBuf};

use anyhow::{Result, ensure};
use ashpd::desktop::background::Background;
use async_io::block_on;

// Flatpak puts it into every program's file system.
const FLATPAK: &str = "/.flatpak-info";
// What the package calls the program.
const PROGRAM: &str = "ferristube";

pub fn is_flatpak() -> bool {
    Path::new(FLATPAK).exists()
}

// An AppImage is mounted anew with each start, so what lasts is the file itself.
pub fn lasting(program: &Path) -> PathBuf {
    let image = var_os("APPIMAGE").map(PathBuf::from).filter(|image| image.is_file());
    let is_inside = var_os("APPDIR").is_some_and(|folder| program.starts_with(folder));
    image.filter(|_| is_inside).unwrap_or_else(|| program.to_owned())
}

// The desktop can ask the person first.
pub fn start_at_sign_in(argument: &str, is_wanted: bool) -> Result<()> {
    let request = Background::request()
        .reason("Starts as an icon beside the clock")
        .auto_start(is_wanted)
        .command([PROGRAM, argument]);
    let answer = block_on(async { request.send().await?.response() })?;
    ensure!(answer.auto_start() == is_wanted, "the desktop said no");
    Ok(())
}
