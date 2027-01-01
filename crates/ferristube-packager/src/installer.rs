use std::env::var_os;
use std::fs::{create_dir_all, write};
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result};

use crate::{Folders, run};

const COMPILER: &str = "ISCC.exe";
// Tells the app that it was installed by this, and so may replace itself with a newer one. The zip has one of its own.
const MARKER: (&str, &str) = ("package", "setup");

pub fn build(folders: &Folders, name: &str, version: &str) -> Result<PathBuf> {
    let compiler = find_compiler().context(
        "the installer needs Inno Setup: run `winget install JRSoftware.InnoSetup`, or set INNO_SETUP_DIR to its folder",
    )?;
    let installed = folders.build.join("installed");
    create_dir_all(&installed)?;
    write(installed.join(MARKER.0), MARKER.1)?;
    run(Command::new(compiler)
        .arg("/Qp")
        .arg(format!("/DAppVersion={version}"))
        .arg(define("Contents", &folders.contents))
        .arg(define("Marker", &installed.join(MARKER.0)))
        .arg(define("Icon", &folders.repository.join("apps/desktop/assets/logo.ico")))
        .arg(format!("/O{}", folders.output.display()))
        .arg(format!("/F{name}"))
        .arg(folders.assets.join("installer.iss")))?;
    Ok(folders.output.join(format!("{name}.exe")))
}

fn define(name: &str, path: &Path) -> String {
    format!("/D{name}={}", path.display())
}

fn find_compiler() -> Option<PathBuf> {
    let chosen = var_os("INNO_SETUP_DIR").map(PathBuf::from);
    let installed = [("ProgramFiles", ""), ("ProgramFiles(x86)", ""), ("LOCALAPPDATA", "Programs")]
        .into_iter()
        .filter_map(|(variable, folder)| Some(PathBuf::from(var_os(variable)?).join(folder)))
        .flat_map(|folder| ["Inno Setup 7", "Inno Setup 6"].map(|version| folder.join(version)));
    chosen.into_iter().chain(installed).map(|folder| folder.join(COMPILER)).find(|path| path.is_file())
}
