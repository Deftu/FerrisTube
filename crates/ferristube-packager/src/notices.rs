use std::fs::{copy, create_dir_all, read_dir};
use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result};
use ferristube_build_sys::ffmpeg_folder;

use crate::{Folders, run};

pub fn add(folders: &Folders) -> Result<()> {
    let licenses = folders.contents.join("licenses");
    let ffmpeg = licenses.join("ffmpeg");
    create_dir_all(&ffmpeg)?;
    for name in ["LICENSE", "THIRD-PARTY.md"] {
        add_file(&folders.repository.join(name), &folders.contents.join(name))?;
    }
    for entry in read_dir(folders.repository.join("licenses"))? {
        let path = entry?.path();
        add_file(&path, &licenses.join(path.file_name().unwrap_or_default()))?;
    }

    let source = ffmpeg_folder()?;
    add_file(&source.join("LICENSE"), &ffmpeg.join("LICENSE.txt"))?;
    // Says which source code it was built from, which the GPL asks for.
    add_file(&source.join("README.txt"), &ffmpeg.join("README.txt"))?;

    run(Command::new("cargo")
        .args(["about", "generate", "--locked", "--config"])
        .arg(folders.assets.join("about.toml"))
        .arg("--manifest-path")
        .arg(folders.repository.join("apps/desktop/Cargo.toml"))
        .arg("--output-file")
        .arg(licenses.join("rust-crates.html"))
        .arg(folders.assets.join("rust-crates.hbs")))
    .context("collecting the crates' licences, which needs `cargo install cargo-about`")
}

fn add_file(from: &Path, to: &Path) -> Result<()> {
    copy(from, to).with_context(|| format!("copying {}", from.display()))?;
    Ok(())
}
