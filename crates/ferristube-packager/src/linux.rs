use std::env::consts::{ARCH, OS};
use std::env::{args, split_paths, var_os};
use std::fs::{File, copy, create_dir_all, read, read_dir, read_to_string, remove_dir_all, write};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, ensure};
use ferristube_build_sys::ffmpeg_folder;
use flate2::Compression;
use flate2::write::GzEncoder;
use sha2::{Digest, Sha256};
use tar::{Builder, EntryType, Header};

use crate::description::write_description;
use crate::{Folders, VERSION, run};

const ID: &str = "dev.deftu.FerrisTube";
const PROGRAM: &str = "ferristube";
// Tells the app that it came from here, and so may look for new versions and replace itself.
const MARKER: (&str, &str) = ("package", "tar");
// Shows the sign-in window. Only this one needs WebKitGTK, so the app starts on computers without it too.
const WINDOW: &str = "ferristube-sign-in";
const WINDOW_PACKAGE: &str = "ferristube-sign-in-sys";
// Of FFmpeg, without its library for cameras, which nothing here uses.
const LIBRARIES: [&str; 6] = ["avcodec", "avfilter", "avformat", "avutil", "swresample", "swscale"];
// Before FFmpeg 8, a GPL build has one more, which `avfilter` needs.
const OLDER_LIBRARY: &str = "postproc";
// Every FFmpeg library contains the options it was built with.
const NOT_SHAREABLE: &[u8] = b"--enable-nonfree";
// The program looks for FFmpeg beside itself first, wherever the folder was put. FFmpeg's libraries need each other, and
// only the older kind of entry counts for them too.
const FIND_LIBRARIES: &str = r#"target."cfg(target_os = \"linux\")".rustflags=["-Clink-arg=-Wl,--disable-new-dtags,-rpath,$ORIGIN/../lib/ferristube"]"#;
// The voice recognizer is C++, which Cargo's settings don't reach. It has to run on other processors too.
const RECOGNIZER: (&str, &str) = ("GGML_NATIVE", "OFF");
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";

// Anywhere else, the argument `linux` only tries out how the package is put together.
pub fn is_wanted() -> bool {
    OS == "linux" || args().nth(1).as_deref() == Some("linux")
}

pub fn build(folders: &Folders) -> Result<()> {
    // Leaves out what only works on Linux: stand-ins take the place of the program and of FFmpeg.
    let is_trial = OS != "linux";
    let contents = folders.build.join("linux").join(PROGRAM);
    if contents.exists() {
        remove_dir_all(&contents).context("emptying the last package")?;
    }
    for folder in ["bin", "lib/ferristube", "share/applications", "share/metainfo"] {
        create_dir_all(contents.join(folder))?;
    }
    add_programs(folders, &contents, is_trial)?;
    write(contents.join("bin").join(MARKER.0), MARKER.1)?;
    add_libraries(&contents, is_trial)?;
    let assets = folders.assets.join("linux");
    add_file(&assets.join(format!("{ID}.desktop")), &contents.join(format!("share/applications/{ID}.desktop")))?;
    add_file(&assets.join(format!("{ID}.metainfo.xml")), &contents.join(format!("share/metainfo/{ID}.metainfo.xml")))?;
    add_icons(folders, &contents)?;
    add_licenses(folders, &contents, is_trial)?;

    create_dir_all(&folders.output)?;
    let name = format!("FerrisTube-{VERSION}-linux-{ARCH}");
    let archive = folders.output.join(format!("{name}.tar.gz"));
    pack(&contents, &archive)?;
    let oldest_system = if is_trial { None } else { Some(c_library()?) };
    write_description(&archive, "linux-tar", oldest_system.as_deref())?;
    println!("{}", archive.display());
    let manifest = add_manifest(folders, &archive)?;
    write_description(&manifest, "linux-flatpak", None)?;
    println!("{}", manifest.display());
    match find_image_tool() {
        Some(tool) if !is_trial => {
            let image = build_image(folders, &contents, &tool, &name)?;
            write_description(&image, "linux-appimage", oldest_system.as_deref())?;
            println!("{}", image.display());
        }
        _ => println!("no AppImage: it needs appimagetool, in APPIMAGETOOL or the PATH"),
    }
    Ok(())
}

fn add_programs(folders: &Folders, contents: &Path, is_trial: bool) -> Result<()> {
    let to = contents.join("bin");
    if is_trial {
        return [PROGRAM, WINDOW].into_iter().try_for_each(|program| {
            write(to.join(program), "stand-in").with_context(|| format!("the stand-in for {program}"))
        });
    }
    let cargo = var_os("CARGO").unwrap_or_else(|| "cargo".into());
    run(Command::new(cargo)
        .current_dir(&folders.repository)
        .env(RECOGNIZER.0, RECOGNIZER.1)
        .args(["build", "--release", "--locked", "--package", PROGRAM, "--package", WINDOW_PACKAGE, "--bins"])
        .args(["--config", FIND_LIBRARIES, "--target-dir"])
        .arg(&folders.build))?;
    [PROGRAM, WINDOW]
        .into_iter()
        .try_for_each(|program| add_file(&folders.build.join("release").join(program), &to.join(program)))
}

fn add_libraries(contents: &Path, is_trial: bool) -> Result<()> {
    let to = contents.join("lib/ferristube");
    if is_trial {
        for library in LIBRARIES {
            write(to.join(format!("lib{library}.so.1")), "stand-in")?;
        }
        return Ok(());
    }
    let from = ffmpeg_folder()?.join("lib");
    let mut missing = LIBRARIES.to_vec();
    for entry in read_dir(&from).with_context(|| format!("reading {}", from.display()))? {
        let library = entry?.path();
        let Some(name) = library.file_name().and_then(|name| name.to_str()) else { continue };
        let Some(known) = LIBRARIES.into_iter().chain([OLDER_LIBRARY]).find(|known| is_library(name, known)) else {
            continue;
        };
        add_file(&library, &to.join(name))?;
        missing.retain(|missing| *missing != known);
        let is_shareable = !read(&library)?.windows(NOT_SHAREABLE.len()).any(|bytes| bytes == NOT_SHAREABLE);
        ensure!(is_shareable, "this FFmpeg was built with --enable-nonfree, so nobody may share it");
    }
    ensure!(missing.is_empty(), "{} has no shared {}", from.display(), missing.join(", "));
    Ok(())
}

// The name that programs load it by has only the first number of the version: `libavutil.so.60`.
fn is_library(name: &str, library: &str) -> bool {
    let version = name.strip_prefix("lib").and_then(|name| name.strip_prefix(library)?.strip_prefix(".so."));
    version.is_some_and(|version| !version.is_empty() && version.bytes().all(|digit| digit.is_ascii_digit()))
}

fn add_icons(folders: &Folders, contents: &Path) -> Result<()> {
    let assets = folders.repository.join("apps/desktop/assets");
    let icons = contents.join("share/icons/hicolor");
    let scalable = icons.join("scalable/apps");
    create_dir_all(&scalable)?;
    add_file(&assets.join("logo.svg"), &scalable.join(format!("{ID}.svg")))?;
    let icon = read(assets.join("logo.ico")).context("reading the icon")?;
    for (side, picture) in pictures(&icon) {
        let folder = icons.join(format!("{side}x{side}/apps"));
        create_dir_all(&folder)?;
        write(folder.join(format!("{ID}.png")), picture)?;
    }
    Ok(())
}

// The PNGs in an ICO file, with their width. Its directory has 16 bytes for each picture: the width comes first, where 0
// stands for 256, and the last two numbers are the length and the place.
fn pictures(icon: &[u8]) -> impl Iterator<Item = (u32, &[u8])> {
    icon.get(6..)
        .unwrap_or_default()
        .as_chunks::<16>()
        .0
        .iter()
        .map_while(move |entry| {
            let number = |at: usize| Some(u32::from_le_bytes(entry[at..at + 4].try_into().ok()?) as usize);
            let (length, place) = (number(8)?, number(12)?);
            let picture = icon.get(place..place.checked_add(length)?)?;
            let side = if entry[0] == 0 { 256 } else { u32::from(entry[0]) };
            Some((side, picture))
        })
        .filter(|(_, picture)| picture.starts_with(PNG))
}

fn add_licenses(folders: &Folders, contents: &Path, is_trial: bool) -> Result<()> {
    let licenses = contents.join("share/licenses").join(ID);
    create_dir_all(licenses.join("ffmpeg"))?;
    for name in ["LICENSE", "THIRD-PARTY.md"] {
        add_file(&folders.repository.join(name), &licenses.join(name))?;
    }
    let others = licenses.join("licenses");
    create_dir_all(&others)?;
    for entry in read_dir(folders.repository.join("licenses"))? {
        let path = entry?.path();
        add_file(&path, &others.join(path.file_name().unwrap_or_default()))?;
    }
    if is_trial {
        return Ok(());
    }
    // The names differ between those who build FFmpeg. One of the files has to say which source it was built from.
    let source = ffmpeg_folder()?;
    let mut has_license = false;
    for name in ["LICENSE", "LICENSE.txt", "COPYING.GPLv3", "README.txt", "README.md", "VERSION"] {
        if source.join(name).is_file() {
            add_file(&source.join(name), &licenses.join("ffmpeg").join(name))?;
            has_license |= !name.starts_with("README") && name != "VERSION";
        }
    }
    ensure!(has_license, "{} has no licence", source.display());
    for (package, page) in
        [("apps/desktop", "rust-crates.html"), ("crates/ferristube-sign-in-sys", "rust-crates-sign-in.html")]
    {
        run(Command::new("cargo")
            .args(["about", "generate", "--locked", "--config"])
            .arg(folders.assets.join("linux/about.toml"))
            .arg("--manifest-path")
            .arg(folders.repository.join(package).join("Cargo.toml"))
            .arg("--output-file")
            .arg(licenses.join(page))
            .arg(folders.assets.join("rust-crates.hbs")))
        .context("collecting the crates' licences, which needs `cargo install cargo-about`")?;
    }
    Ok(())
}

// All of it is in one folder. The files belong to nobody in particular, and only what runs may be run, whatever the
// file system here says about them.
fn pack(contents: &Path, archive: &Path) -> Result<()> {
    let file = File::create(archive).with_context(|| format!("creating {}", archive.display()))?;
    let mut tar = Builder::new(GzEncoder::new(file, Compression::best()));
    pack_folder(&mut tar, contents, PROGRAM)?;
    tar.into_inner()?.finish()?.flush()?;
    Ok(())
}

fn pack_folder<W: Write>(tar: &mut Builder<W>, folder: &Path, name: &str) -> Result<()> {
    let mut header = Header::new_gnu();
    header.set_entry_type(EntryType::Directory);
    header.set_mode(0o755);
    header.set_size(0);
    tar.append_data(&mut header, format!("{name}/"), [].as_slice())?;
    let mut paths = read_dir(folder)?.map(|entry| Ok(entry?.path())).collect::<Result<Vec<_>>>()?;
    paths.sort();
    for path in paths {
        let file_name = path.file_name().unwrap_or_default().to_string_lossy();
        let name = format!("{name}/{file_name}");
        if path.is_dir() {
            pack_folder(tar, &path, &name)?;
            continue;
        }
        let file = File::open(&path).with_context(|| format!("reading {}", path.display()))?;
        let mut header = Header::new_gnu();
        header.set_entry_type(EntryType::Regular);
        header.set_mode(if [PROGRAM, WINDOW].contains(&&*file_name) { 0o755 } else { 0o644 });
        header.set_size(file.metadata()?.len());
        tar.append_data(&mut header, &name, file)?;
    }
    Ok(())
}

fn add_manifest(folders: &Folders, archive: &Path) -> Result<PathBuf> {
    let sum: String = Sha256::digest(read(archive)?).iter().map(|byte| format!("{byte:02x}")).collect();
    let name = archive.file_name().unwrap_or_default().to_string_lossy();
    let manifest = read_to_string(folders.assets.join("linux/flatpak.yml")).context("reading the manifest")?;
    let path = folders.output.join(format!("{ID}.yml"));
    write(&path, manifest.replace("{ARCHIVE}", &name).replace("{SHA256}", &sum))?;
    Ok(path)
}

// The version of this computer's C library, such as 2.39. The programs need this one or a newer one.
fn c_library() -> Result<String> {
    let output = Command::new("getconf").arg("GNU_LIBC_VERSION").output().context("starting getconf")?;
    let answer = String::from_utf8(output.stdout)?;
    let version = answer.trim().strip_prefix("glibc ").context("this computer has another C library than glibc")?;
    Ok(version.to_owned())
}

fn find_image_tool() -> Option<PathBuf> {
    let name = "appimagetool";
    let chosen = var_os("APPIMAGETOOL").map(PathBuf::from);
    let folders = var_os("PATH").map(|folders| split_paths(&folders).collect::<Vec<_>>());
    let found = folders.into_iter().flatten().map(|folder| folder.join(name));
    chosen.into_iter().chain(found).find(|path| path.is_file())
}

fn build_image(folders: &Folders, contents: &Path, tool: &Path, name: &str) -> Result<PathBuf> {
    let root = folders.build.join("linux/AppDir");
    if root.exists() {
        remove_dir_all(&root).context("emptying the last AppImage")?;
    }
    create_dir_all(&root)?;
    run(Command::new("cp").arg("-r").arg(contents).arg(root.join("usr")))?;
    run(Command::new("ln").args(["-s", "usr/bin/ferristube"]).arg(root.join("AppRun")))?;
    add_file(&contents.join(format!("share/applications/{ID}.desktop")), &root.join(format!("{ID}.desktop")))?;
    add_file(&contents.join(format!("share/icons/hicolor/256x256/apps/{ID}.png")), &root.join(format!("{ID}.png")))?;
    let image = folders.output.join(format!("{name}.AppImage"));
    run(Command::new(tool).env("ARCH", ARCH).arg(&root).arg(&image))?;
    Ok(image)
}

fn add_file(from: &Path, to: &Path) -> Result<()> {
    copy(from, to).with_context(|| format!("copying {}", from.display()))?;
    Ok(())
}
