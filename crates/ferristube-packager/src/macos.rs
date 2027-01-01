mod icon;
mod libraries;
mod licenses;
mod signature;

use std::env::consts::ARCH;
use std::env::var_os;
use std::fs::{copy, create_dir_all, read_to_string, remove_dir_all, write};
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result};

use crate::description::write_description;
use crate::{Folders, VERSION, run};

const PROGRAM: &str = "ferristube";
const APP: &str = "FerrisTube.app";
// The oldest macOS that the app is built for. Its libraries may need a newer one.
const OLDEST_SYSTEM: &str = "12.0";
// By which devices find each other in a network. The same as in `ferristube-link`.
const SERVICE: &str = "_ferristube._udp";
// Cargo's settings don't reach the voice recognizer, which is C++. Without this, it only runs on processors like the
// one it was built on.
const RECOGNIZER: (&str, &str) = ("GGML_NATIVE", "OFF");

// The places in the bundle that everything goes to.
struct Bundle {
    root: PathBuf,
    program: PathBuf,
    libraries: PathBuf,
    resources: PathBuf,
}

impl Bundle {
    fn create(folder: &Path) -> Result<Self> {
        let root = folder.join(APP);
        let contents = root.join("Contents");
        let bundle = Self {
            program: contents.join("MacOS").join(PROGRAM),
            libraries: contents.join("Frameworks"),
            resources: contents.join("Resources"),
            root,
        };
        for folder in [&contents.join("MacOS"), &bundle.libraries, &bundle.resources] {
            create_dir_all(folder).with_context(|| format!("creating {}", folder.display()))?;
        }
        Ok(bundle)
    }

    fn describe(&self, assets: &Path, oldest_system: &str) -> Result<()> {
        let contents = self.root.join("Contents");
        let template = assets.join("Info.plist");
        let info = read_to_string(&template).with_context(|| format!("reading {}", template.display()))?;
        write(contents.join("Info.plist"), fill_in(&info, oldest_system))?;
        write(contents.join("PkgInfo"), "APPL????")?;
        Ok(())
    }
}

fn fill_in(info: &str, oldest_system: &str) -> String {
    info.replace("@VERSION@", VERSION).replace("@SYSTEM@", oldest_system).replace("@SERVICE@", SERVICE)
}

// Makes FerrisTube.app for the kind of processor that this runs on, and a disk image with it.
pub fn build(folders: &Folders) -> Result<PathBuf> {
    let assets = folders.assets.join("macos");
    let bundle = Bundle::create(&folders.contents)?;
    icon::write(&folders.repository.join("apps/desktop/assets/logo.svg"), &bundle.resources.join("FerrisTube.icns"))?;
    build_program(folders, &bundle.program)?;
    let copied = libraries::add(&bundle.program, &bundle.libraries)?;
    let oldest_system = libraries::oldest_system(&copied, OLDEST_SYSTEM)?;
    bundle.describe(&assets, &oldest_system)?;
    licenses::add(folders, &bundle.resources, &copied)?;
    // Tells the app that it came from here, and so may look for new versions.
    write(bundle.resources.join("package"), "dmg")?;
    // Everything that changes a file breaks its signature, so this comes last.
    signature::add(&bundle.root, &copied, &assets.join("entitlements.plist"))?;
    let image = pack(folders, &bundle.root)?;
    write_description(&image, if ARCH == "aarch64" { "mac-arm64" } else { "mac-x64" }, Some(&oldest_system))?;
    Ok(image)
}

fn build_program(folders: &Folders, to: &Path) -> Result<()> {
    let cargo = var_os("CARGO").unwrap_or_else(|| "cargo".into());
    run(Command::new(cargo)
        .current_dir(&folders.repository)
        .env(RECOGNIZER.0, RECOGNIZER.1)
        .env("MACOSX_DEPLOYMENT_TARGET", OLDEST_SYSTEM)
        .args(["build", "--release", "--locked", "--package", "ferristube", "--target-dir"])
        .arg(&folders.build))?;
    let program = folders.build.join("release").join(PROGRAM);
    copy(&program, to).with_context(|| format!("copying {}", program.display()))?;
    Ok(())
}

// People open it and drag the app onto the folder beside it.
fn pack(folders: &Folders, app: &Path) -> Result<PathBuf> {
    let image = folders.build.join("image");
    if image.exists() {
        remove_dir_all(&image).context("emptying the last disk image")?;
    }
    create_dir_all(&image)?;
    // Unlike a plain copy, these keep links and signatures.
    run(Command::new("ditto").arg(app).arg(image.join(APP)))?;
    run(Command::new("ln").args(["-s", "/Applications"]).arg(image.join("Applications")))?;
    let processor = if ARCH == "aarch64" { "apple-silicon" } else { "intel" };
    let path = folders.output.join(format!("FerrisTube-{VERSION}-{processor}.dmg"));
    run(Command::new("hdiutil")
        .args(["create", "-volname", "FerrisTube", "-format", "UDZO", "-ov", "-srcfolder"])
        .arg(&image)
        .arg(&path))?;
    signature::add_to_image(&path)?;
    Ok(path)
}
