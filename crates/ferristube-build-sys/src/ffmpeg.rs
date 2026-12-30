use std::env::var_os;
use std::fs::{copy, metadata, read_dir};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};

const FOLDER: &str = "FFMPEG_DIR";
// For cameras and microphones. Nothing else in FFmpeg needs it.
const UNUSED: &str = "avdevice";

pub fn ffmpeg_folder() -> Result<PathBuf> {
    var_os(FOLDER).map(PathBuf::from).with_context(|| format!("{FOLDER} has to name FFmpeg's folder"))
}

// For the app's build script. Only Windows looks for DLLs beside the program.
pub fn put_ffmpeg_beside_app() -> Result<()> {
    if !is_for_windows() {
        return Ok(());
    }
    println!("cargo::rerun-if-env-changed={FOLDER}");
    println!("cargo::rerun-if-changed={}", ffmpeg_folder()?.join("bin").display());
    let out = PathBuf::from(var_os("OUT_DIR").context("only a build script can do this")?);
    // Cargo has no variable for the folder of the finished program: this is `<it>/build/<package>/out`.
    let beside = out.ancestors().nth(3).context("the build folder isn't laid out as expected")?;
    copy_ffmpeg(beside)
}

// The system that the app is built for, which can be another one than this script runs on.
pub(crate) fn is_for_windows() -> bool {
    var_os("CARGO_CFG_TARGET_OS").is_some_and(|system| system == "windows")
}

pub fn copy_ffmpeg(to: &Path) -> Result<()> {
    let from = ffmpeg_folder()?.join("bin");
    let mut count = 0;
    for entry in read_dir(&from).with_context(|| format!("reading {}", from.display()))? {
        let library = entry?.path();
        let name = library.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
        if !name.ends_with(".dll") || name.starts_with(UNUSED) {
            continue;
        }
        count += 1;
        let copied = to.join(library.file_name().unwrap_or_default());
        // An app that runs from this folder would keep the file from being replaced.
        if !is_same(&library, &copied) {
            copy(&library, &copied).with_context(|| format!("copying {name}"))?;
        }
    }
    ensure!(count > 0, "{} has no DLLs, so this isn't a shared build of FFmpeg", from.display());
    Ok(())
}

fn is_same(left: &Path, right: &Path) -> bool {
    let (Ok(left), Ok(right)) = (metadata(left), metadata(right)) else { return false };
    left.len() == right.len() && left.modified().ok() == right.modified().ok()
}
