use std::env::var_os;
use std::fs::{copy, read, read_dir};
use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result, ensure};
use ferristube_build_sys::copy_ffmpeg;

use crate::{Folders, run};

const PROGRAM: &str = "ferristube.exe";
// The voice recognizer is C++, which Cargo's settings don't reach. The first one lets it run on other processors than
// the one it was built on, and the others are the same as `STATIC_RUNTIME`.
const RECOGNIZER: [(&str, &str); 3] =
    [("GGML_NATIVE", "OFF"), ("CMAKE_POLICY_DEFAULT_CMP0091", "NEW"), ("CMAKE_MSVC_RUNTIME_LIBRARY", "MultiThreaded")];
// Puts Microsoft's C++ runtime into the program, because not every PC has it installed.
pub const STATIC_RUNTIME: &str = r#"target."cfg(windows)".rustflags=["-Ctarget-feature=+crt-static"]"#;
// Every FFmpeg library contains the options it was built with.
const NOT_SHAREABLE: &[u8] = b"--enable-nonfree";

pub fn add(folders: &Folders) -> Result<()> {
    let cargo = var_os("CARGO").unwrap_or_else(|| "cargo".into());
    run(Command::new(cargo)
        .current_dir(&folders.repository)
        .envs(RECOGNIZER)
        .args(["build", "--release", "--locked", "--package", "ferristube", "--config", STATIC_RUNTIME, "--target-dir"])
        .arg(&folders.build))?;
    let program = folders.build.join("release").join(PROGRAM);
    copy(&program, folders.contents.join(PROGRAM)).with_context(|| format!("copying {}", program.display()))?;
    copy_ffmpeg(&folders.contents)?;
    check_ffmpeg(&folders.contents)
}

fn check_ffmpeg(folder: &Path) -> Result<()> {
    for entry in read_dir(folder)? {
        let path = entry?.path();
        let is_library = path.file_name().is_some_and(|name| name.to_string_lossy().starts_with("avutil"));
        if is_library {
            let is_shareable = !read(&path)?.windows(NOT_SHAREABLE.len()).any(|bytes| bytes == NOT_SHAREABLE);
            ensure!(is_shareable, "this FFmpeg was built with --enable-nonfree, so nobody may share it");
        }
    }
    Ok(())
}
