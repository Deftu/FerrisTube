mod android;
mod app;
mod archive;
mod description;
mod drawing;
mod installer;
mod ios;
mod keys;
mod linux;
mod macos;
mod notices;

use std::env::consts::OS;
use std::fs::{create_dir_all, remove_dir_all};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;

use anyhow::{Context, Result, anyhow, ensure};

use self::description::write_description;

const VERSION: &str = env!("CARGO_PKG_VERSION");
// The same as `MinVersion` in `installer.iss`.
const OLDEST_WINDOWS: &str = "10.0.17763";

pub struct Folders {
    pub repository: PathBuf,
    pub assets: PathBuf,
    pub build: PathBuf,
    // What gets installed or unzipped.
    pub contents: PathBuf,
    pub output: PathBuf,
}

fn main() -> Result<()> {
    let package = Path::new(env!("CARGO_MANIFEST_DIR"));
    let repository = package.ancestors().nth(2).context("this package isn't in the repository")?.to_owned();
    let build = repository.join("target").join("package");
    let folders = Folders {
        assets: package.join("assets"),
        contents: build.join("contents"),
        output: repository.join("target").join("dist"),
        build,
        repository,
    };

    keys::check(&folders.repository)?;
    if android::is_wanted() {
        println!("{}", android::build(&folders)?.display());
        return Ok(());
    }
    if ios::is_wanted() {
        println!("{}", ios::build(&folders)?.display());
        return Ok(());
    }
    if linux::is_wanted() {
        return linux::build(&folders);
    }
    if folders.contents.exists() {
        remove_dir_all(&folders.contents).context("emptying the last package")?;
    }
    create_dir_all(&folders.contents)?;
    create_dir_all(&folders.output)?;
    if OS == "macos" {
        println!("{}", macos::build(&folders)?.display());
        return Ok(());
    }
    app::add(&folders)?;
    notices::add(&folders)?;

    let name = format!("FerrisTube-{VERSION}-x64");
    let (portable, installer) = thread::scope(|scope| {
        let installer = scope.spawn(|| installer::build(&folders, &format!("{name}-setup"), VERSION));
        let portable = archive::build(&folders, &format!("{name}-portable"));
        (portable, installer.join().unwrap_or_else(|_| Err(anyhow!("the installer's thread panicked"))))
    });
    for (kind, package) in [("windows-zip", portable?), ("windows-setup", installer?)] {
        write_description(&package, kind, Some(OLDEST_WINDOWS))?;
        println!("{}", package.display());
    }
    Ok(())
}

pub fn run(command: &mut Command) -> Result<()> {
    let program = command.get_program().to_string_lossy().into_owned();
    let status = command.status().with_context(|| format!("starting {program}"))?;
    ensure!(status.success(), "{program} failed: {status}");
    Ok(())
}
