use std::collections::BTreeMap;
use std::env::var_os;
use std::fs::{copy, read, set_permissions};
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, ensure};

use crate::run;

// Every FFmpeg library contains the options it was built with.
const NOT_SHAREABLE: &[u8] = b"--enable-nonfree";
// Only the system's own libraries are on every Mac.
const SYSTEM: [&str; 2] = ["/usr/lib/", "/System/"];

pub struct Library {
    pub from: PathBuf,
    pub to: PathBuf,
}

// Copies every library that the program needs and macOS doesn't have, also those that only the others need. They find
// each other through the folder, wherever the app is.
pub fn add(program: &Path, folder: &Path) -> Result<Vec<Library>> {
    let mut copied = BTreeMap::new();
    let mut waiting = vec![(program.to_owned(), program.to_owned())];
    while let Some((from, to)) = waiting.pop() {
        for needed in needed(&to)? {
            let library = find(&needed, &from)?;
            let name = needed.rsplit('/').next().unwrap_or(&needed).to_owned();
            let (target, own_name) = (folder.join(&name), format!("@rpath/{name}"));
            run(Command::new("install_name_tool").args(["-change", &needed, &own_name]).arg(&to))?;
            if copied.contains_key(&name) {
                continue;
            }
            copy(&library, &target).with_context(|| format!("copying {}", library.display()))?;
            make_writable(&target)?;
            run(Command::new("install_name_tool").args(["-id", &own_name]).arg(&target))?;
            check(&target)?;
            waiting.push((library.clone(), target.clone()));
            copied.insert(name, Library { from: library, to: target });
        }
    }
    run(Command::new("install_name_tool").args(["-add_rpath", "@executable_path/../Frameworks"]).arg(program))?;
    ensure!(!copied.is_empty(), "the program needs no FFmpeg libraries, so this isn't a shared build of FFmpeg");
    Ok(copied.into_values().collect())
}

// The oldest macOS that takes the app and all of these. An older one would only say that a library can't be loaded.
pub fn oldest_system(libraries: &[Library], of_program: &str) -> Result<String> {
    let mut oldest = of_program.to_owned();
    for library in libraries {
        let output = Command::new("otool").arg("-l").arg(&library.to).output().context("starting otool")?;
        ensure!(output.status.success(), "otool can't read {}", library.to.display());
        let output = String::from_utf8_lossy(&output.stdout);
        // A line like "    minos 15.0".
        let versions = output.lines().filter_map(|line| line.trim().strip_prefix("minos "));
        oldest = versions
            .map(str::to_owned)
            .fold(oldest, |oldest, one| if number(&one) > number(&oldest) { one } else { oldest });
    }
    Ok(oldest)
}

fn number(version: &str) -> Vec<u32> {
    version.split('.').map_while(|part| part.trim().parse().ok()).collect()
}

// What a program or a library asks for, without what belongs to the system and without itself.
fn needed(file: &Path) -> Result<Vec<String>> {
    let output = Command::new("otool").arg("-L").arg(file).output().context("starting otool")?;
    ensure!(output.status.success(), "otool can't read {}", file.display());
    let name = file.file_name().and_then(|name| name.to_str()).unwrap_or_default();
    Ok(listed(&String::from_utf8_lossy(&output.stdout), name))
}

// Lines like "	/opt/homebrew/lib/libdav1d.7.dylib (compatibility version 8.0.0, current version 8.0.0)".
fn listed(output: &str, own_name: &str) -> Vec<String> {
    let paths = output.lines().filter_map(|line| line.strip_prefix('\t')?.split_once(" (compatibility"));
    let paths = paths.map(|(path, _)| path);
    paths
        .filter(|path| !SYSTEM.iter().any(|folder| path.starts_with(folder)))
        .filter(|path| path.rsplit('/').next() != Some(own_name))
        .map(str::to_owned)
        .collect()
}

// Some libraries name each other by a place that depends on the one that asks.
fn find(needed: &str, asked_by: &Path) -> Result<PathBuf> {
    let name = needed.rsplit('/').next().unwrap_or(needed);
    let mut places = Vec::new();
    if needed.starts_with('@') {
        let beside_loader = needed.strip_prefix("@loader_path/").unwrap_or(name);
        // Homebrew's folders are full of links, and the libraries behind them count from where they really are.
        for asked_by in [asked_by.to_owned(), asked_by.canonicalize()?] {
            let folder = asked_by.parent().context("a library is in no folder")?;
            places.extend([folder.join(beside_loader), folder.join(name)]);
        }
    } else {
        places.push(PathBuf::from(needed));
    }
    places.extend(var_os("FFMPEG_DIR").map(|folder| Path::new(&folder).join("lib").join(name)));
    let found = places.into_iter().find(|place| place.is_file());
    found.with_context(|| format!("{} needs {needed}, which isn't there", asked_by.display()))
}

// Homebrew's files can't be written to, and `install_name_tool` changes them in place.
fn make_writable(file: &Path) -> Result<()> {
    let mut permissions = file.metadata()?.permissions();
    #[expect(clippy::permissions_set_readonly_false, reason = "the copy is only for the package")]
    permissions.set_readonly(false);
    Ok(set_permissions(file, permissions)?)
}

fn check(library: &Path) -> Result<()> {
    let is_ffmpeg = library.file_name().is_some_and(|name| name.to_string_lossy().starts_with("libavutil"));
    if is_ffmpeg {
        let is_shareable = !read(library)?.windows(NOT_SHAREABLE.len()).any(|bytes| bytes == NOT_SHAREABLE);
        ensure!(is_shareable, "this FFmpeg was built with --enable-nonfree, so nobody may share it");
    }
    Ok(())
}
