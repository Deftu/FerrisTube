use std::env::{args, var, var_os};
use std::fs::{File, copy as copy_file, create_dir_all, read_dir, read_to_string, remove_dir_all, write};
use std::io::copy;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail, ensure};
use resvg::tiny_skia::Color;
use resvg::usvg::Tree;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use crate::description::write_description;
use crate::drawing::{draw_all, read_drawing, read_drawing_in};
use crate::keys::is_release;
use crate::{Folders, VERSION, run};

// What Cargo calls the program, and what it's called in the app.
const BUILT: &str = "ferristube-iphone";
const PROGRAM: &str = "FerrisTube";
const APP: &str = "FerrisTube.app";
// The oldest iOS that the app runs on. FFmpeg is built for the same one.
const OLDEST_SYSTEM: &str = "15.0";
// What iOS looks for behind an icon's name, and how many pixels the sides have.
const SIZES: [(&str, u32); 5] = [
    ("60x60@2x.png", 120),
    ("60x60@3x.png", 180),
    ("76x76@2x~ipad.png", 152),
    ("83.5x83.5@2x~ipad.png", 167),
    ("1024x1024.png", 1024),
];
// The same as what a launcher shows on Android.
const MARGIN: f32 = 1.0 / 9.0;
const YOUTUBE_MARGIN: f32 = 0.15;
const REPOSITORY: &str = "Deftu/FerrisTube";
const RUNNABLE: u32 = 0o755;
const READABLE: u32 = 0o644;

// Needs a Mac with Xcode. The argument `ios` asks for it.
pub fn is_wanted() -> bool {
    args().nth(1).as_deref() == Some("ios")
}

struct Kind {
    target: &'static str,
    // What Cargo's variables call it.
    variable: &'static str,
    sdk: &'static str,
    // For Clang.
    system: &'static str,
    platform: &'static str,
}

const PHONE: Kind = Kind {
    target: "aarch64-apple-ios",
    variable: "aarch64_apple_ios",
    sdk: "iphoneos",
    system: "arm64-apple-ios15.0",
    platform: "iPhoneOS",
};
const SIMULATOR: Kind = Kind {
    target: "aarch64-apple-ios-sim",
    variable: "aarch64_apple_ios_sim",
    sdk: "iphonesimulator",
    system: "arm64-apple-ios15.0-simulator",
    platform: "iPhoneSimulator",
};

const SIMULATOR_RIGHTS: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>application-identifier</key>
    <string>SIMULATOR.dev.deftu.ferristube</string>
    <key>keychain-access-groups</key>
    <array>
        <string>SIMULATOR.dev.deftu.ferristube</string>
    </array>
</dict>
</plist>
"#;

// An IPA that nobody has signed, as whoever installs it has to do that. With `simulator` after `ios`, it's an app for the
// simulator instead.
pub fn build(folders: &Folders) -> Result<PathBuf> {
    let kind = match args().nth(2).as_deref() {
        None => PHONE,
        Some("simulator") => SIMULATOR,
        Some(other) => bail!("there is no app for \"{other}\""),
    };
    let ffmpeg = var_os("FFMPEG_DIR").map(PathBuf::from);
    let ffmpeg = ffmpeg.context("FFMPEG_DIR has to name what crates/ferristube-build-sys/ios/ffmpeg.sh has built")?;
    let work = folders.build.join(kind.sdk);
    if work.exists() {
        remove_dir_all(&work).context("emptying the last package")?;
    }
    let app = work.join("Payload").join(APP);
    create_dir_all(&app)?;
    create_dir_all(&folders.output)?;
    build_program(folders, &kind, &ffmpeg, &app.join(PROGRAM))?;
    describe(folders, &kind, &app)?;
    add_icons(folders, &app)?;
    add_licences(folders, &ffmpeg, &app.join("licenses"))?;
    if kind.sdk == SIMULATOR.sdk {
        // It only starts what has any signature.
        run(Command::new("codesign").args(["--force", "--sign", "-"]).arg(&app))?;
        return Ok(app);
    }
    let package = folders.output.join(format!("FerrisTube-{VERSION}-ios-unsigned.ipa"));
    pack(&work, &package)?;
    write_description(&package, "ios-arm64", Some(OLDEST_SYSTEM))?;
    Ok(package)
}

fn build_program(folders: &Folders, kind: &Kind, ffmpeg: &Path, to: &Path) -> Result<()> {
    let sdk = answer(Command::new("xcrun").args(["--sdk", kind.sdk, "--show-sdk-path"]))?;
    let libraries = ffmpeg.join("lib");
    let libraries = libraries.to_str().context("FFmpeg's folder has an odd name")?;
    let cargo = var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let mut linking = Vec::new();
    if kind.sdk == SIMULATOR.sdk {
        // Nobody signs it for a team, but without one the Keychain refuses the app. A phone gets this from the signature.
        let rights = folders.build.join("simulator-rights.plist");
        write(&rights, SIMULATOR_RIGHTS)?;
        linking.push(format!("-Clink-arg=-Wl,-sectcreate,__TEXT,__entitlements,{}", rights.display()));
    }
    run(Command::new(cargo)
        .current_dir(&folders.repository)
        .env("IPHONEOS_DEPLOYMENT_TARGET", OLDEST_SYSTEM)
        .env(format!("CARGO_TARGET_{}_RUSTFLAGS", kind.variable.to_uppercase()), format!("-Lnative={libraries}"))
        .env(format!("BINDGEN_EXTRA_CLANG_ARGS_{}", kind.variable), format!("--target={} -isysroot {sdk}", kind.system))
        .args(["rustc", "--release", "--locked", "--package", "ferristube-mobile", "--bin", BUILT])
        .args(["--features", "iphone", "--target", kind.target, "--target-dir"])
        .arg(&folders.build)
        .arg("--")
        .args(linking))?;
    let built = folders.build.join(kind.target).join("release").join(BUILT);
    copy_file(&built, to).with_context(|| format!("copying {}", built.display()))?;
    run(Command::new("xcrun").args(["strip", "-Sx"]).arg(to))
}

fn answer(command: &mut Command) -> Result<String> {
    let program = command.get_program().to_string_lossy().into_owned();
    let output = command.output().with_context(|| format!("starting {program}"))?;
    ensure!(output.status.success(), "{program}: {}", String::from_utf8_lossy(&output.stderr));
    Ok(String::from_utf8(output.stdout)?.trim().to_owned())
}

fn describe(folders: &Folders, kind: &Kind, app: &Path) -> Result<()> {
    let template = folders.repository.join("apps/mobile/ios/Info.plist");
    let info = read_to_string(&template).with_context(|| format!("reading {}", template.display()))?;
    let info = info
        .replace("@VERSION@", VERSION)
        .replace("@SYSTEM@", OLDEST_SYSTEM)
        .replace("@PLATFORM@", kind.platform)
        .replace("@SDK@", kind.sdk)
        .replace("@PUBLISHED@", if is_published(kind) { "yes" } else { "no" });
    let path = app.join("Info.plist");
    write(&path, info)?;
    write(app.join("PkgInfo"), "APPL????")?;
    run(Command::new("plutil").arg("-lint").arg(path))
}

// A release of somebody else's copy of the repository has its own packages, which aren't the ones that the app looks for.
fn is_published(kind: &Kind) -> bool {
    kind.sdk == PHONE.sdk && is_release() && var("GITHUB_REPOSITORY").is_ok_and(|name| name == REPOSITORY)
}

struct AppIcon {
    // As in `Info.plist`.
    name: &'static str,
    drawings: Vec<Tree>,
    margin: f32,
    // iOS would show what's see-through as black.
    background: Color,
}

fn add_icons(folders: &Folders, app: &Path) -> Result<()> {
    let desktop = folders.repository.join("apps/desktop/assets");
    let shared = folders.repository.join("crates/ferristube-look/assets/icons");
    let youtube = vec![
        read_drawing_in(&shared.join("youtube.svg"), "#ff0033")?,
        read_drawing_in(&shared.join("youtube-play.svg"), "#ffffff")?,
    ];
    // Its corners are rounder than those that iOS cuts, so its rim's own brown goes on behind them.
    let rim = Color::from_rgba8(0x75, 0x52, 0x34, 0xff);
    let icons = [
        AppIcon {
            name: "AppIcon",
            drawings: vec![read_drawing(&desktop.join("logo.svg"))?],
            margin: MARGIN,
            background: Color::WHITE,
        },
        AppIcon { name: "YouTube", drawings: youtube, margin: YOUTUBE_MARGIN, background: Color::WHITE },
        AppIcon {
            name: "ClassicTv",
            drawings: vec![read_drawing(&desktop.join("classic-tv.svg"))?],
            margin: 0.0,
            background: rim,
        },
    ];
    for AppIcon { name, drawings, margin, background } in &icons {
        for (size, side) in SIZES {
            let picture = draw_all(drawings, side, *margin, Some(*background))?;
            write(app.join(format!("{name}{size}")), picture)?;
        }
    }
    Ok(())
}

fn add_licences(folders: &Folders, ffmpeg: &Path, to: &Path) -> Result<()> {
    create_dir_all(to)?;
    let add = |from: &Path| -> Result<()> {
        let name = from.file_name().unwrap_or_default();
        copy_file(from, to.join(name)).with_context(|| format!("copying {}", from.display()))?;
        Ok(())
    };
    for name in ["LICENSE", "THIRD-PARTY.md"] {
        add(&folders.repository.join(name))?;
    }
    for entry in read_dir(folders.repository.join("licenses"))? {
        add(&entry?.path())?;
    }
    for name in ["ffmpeg.txt", "dav1d.txt"] {
        add(&ffmpeg.join("licenses").join(name))?;
    }
    run(Command::new("cargo")
        .args(["about", "generate", "--locked", "--config"])
        .arg(folders.assets.join("ios/about.toml"))
        .arg("--manifest-path")
        .arg(folders.repository.join("apps/mobile/Cargo.toml"))
        .arg("--output-file")
        .arg(to.join("rust-crates.html"))
        .arg(folders.assets.join("rust-crates.hbs")))
    .context("collecting the crates' licences, which needs `cargo install cargo-about`")
}

fn pack(work: &Path, package: &Path) -> Result<()> {
    let mut zip = ZipWriter::new(File::create(package).with_context(|| format!("creating {}", package.display()))?);
    add_folder(&mut zip, &work.join("Payload"), "Payload")?;
    zip.finish()?;
    Ok(())
}

fn add_folder(zip: &mut ZipWriter<File>, folder: &Path, name: &str) -> Result<()> {
    zip.add_directory(format!("{name}/"), SimpleFileOptions::default().unix_permissions(RUNNABLE))?;
    for entry in read_dir(folder)? {
        let path = entry?.path();
        let file_name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let name = format!("{name}/{file_name}");
        if path.is_dir() {
            add_folder(zip, &path, &name)?;
            continue;
        }
        let permissions = if file_name == PROGRAM { RUNNABLE } else { READABLE };
        let options =
            SimpleFileOptions::default().compression_method(CompressionMethod::Deflated).unix_permissions(permissions);
        zip.start_file(name, options)?;
        let mut file = File::open(&path).with_context(|| format!("reading {}", path.display()))?;
        copy(&mut file, zip)?;
    }
    Ok(())
}
