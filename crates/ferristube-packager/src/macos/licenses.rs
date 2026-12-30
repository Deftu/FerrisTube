use std::env::consts::ARCH;
use std::fs::{copy, create_dir_all, read_dir, write};
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result};

use super::libraries::Library;
use crate::{Folders, run};

const NAMES: [&str; 3] = ["license", "licence", "copying"];
// How far above a library its package can begin.
const DEPTH: usize = 4;

// The same as in the packages for Windows, and those of the libraries in the bundle.
pub fn add(folders: &Folders, resources: &Path, libraries: &[Library]) -> Result<()> {
    let to = resources.join("licenses");
    create_dir_all(&to)?;
    for name in ["LICENSE", "THIRD-PARTY.md"] {
        add_file(&folders.repository.join(name), &resources.join(name))?;
    }
    for entry in read_dir(folders.repository.join("licenses"))? {
        let path = entry?.path();
        add_file(&path, &to.join(path.file_name().unwrap_or_default()))?;
    }
    add_libraries(&to.join("libraries"), libraries)?;
    run(Command::new("cargo")
        .args(["about", "generate", "--locked", "--config"])
        .arg(folders.assets.join("about.toml"))
        .args(["--target", &format!("{ARCH}-apple-darwin")])
        .arg("--manifest-path")
        .arg(folders.repository.join("apps/desktop/Cargo.toml"))
        .arg("--output-file")
        .arg(to.join("rust-crates.html"))
        .arg(folders.assets.join("rust-crates.hbs")))
    .context("collecting the crates' licences, which needs `cargo install cargo-about`")
}

// Homebrew keeps the licence of each package in the package's own folder, whose name is the version. The GPL also asks
// for a word on which source code FFmpeg was built from.
fn add_libraries(folder: &Path, libraries: &[Library]) -> Result<()> {
    create_dir_all(folder)?;
    let mut list = String::from("The libraries in FerrisTube, and the packages they come from:\n\n");
    let mut missing = Vec::new();
    for library in libraries {
        let name = library.to.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let Some((package, files)) = package(&library.from)? else {
            missing.push(name);
            continue;
        };
        list += &format!("{name}: {}\n", package.display());
        let to = folder.join(&name);
        create_dir_all(&to)?;
        for file in files {
            add_file(&file, &to.join(file.file_name().unwrap_or_default()))?;
        }
    }
    write(folder.join("libraries.txt"), list)?;
    if !missing.is_empty() {
        println!("Add these licences to {} before you share this: {}", folder.display(), missing.join(", "));
    }
    Ok(())
}

// The closest folder above the library that has a licence.
fn package(library: &Path) -> Result<Option<(PathBuf, Vec<PathBuf>)>> {
    let real = library.canonicalize()?;
    for folder in real.ancestors().skip(1).take(DEPTH) {
        let mut files = Vec::new();
        for entry in read_dir(folder)? {
            let path = entry?.path();
            let name = path.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
            if path.is_file() && NAMES.iter().any(|start| name.starts_with(start)) {
                files.push(path);
            }
        }
        if !files.is_empty() {
            files.sort();
            return Ok(Some((folder.to_owned(), files)));
        }
    }
    Ok(None)
}

fn add_file(from: &Path, to: &Path) -> Result<()> {
    copy(from, to).with_context(|| format!("copying {}", from.display()))?;
    Ok(())
}
