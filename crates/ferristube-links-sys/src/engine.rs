use std::collections::BTreeSet;
use std::fs::{read_dir, read_to_string};
use std::path::{Path, PathBuf};

use crate::Engine;

pub const OTHER: &str = "not built on Firefox or Chromium";
const ELECTRON: &str = "an app with a browser inside, not a browser";
const FORGETS: &str = "never writes down its cookies";
const NEEDS_ACCOUNT: &str = "asks for an account of its own first";
const OTHER_GECKO: &str = "shares Firefox's engine, but isn't built on Firefox";

const GECKO_FILES: [&str; 6] = ["application.ini", "platform.ini", "omni.ja", "libxul.so", "xul.dll", "xul"];
// Browsers built on Firefox keep its number, because extensions ask for it. Mail programs and the like have their own.
const FIREFOX_ID: &str = "{ec8030f7-c20a-464f-9b0e-13a3a9e97384}";
// These always browse privately. The folders are beside their programs.
const PRIVATE_FOLDERS: [&str; 2] = ["torbrowser", "mullvadbrowser"];
const PRIVATE_NAMES: [&str; 4] = ["tor browser", "torbrowser", "mullvad browser", "mullvadbrowser"];
const ELECTRON_FILES: [&str; 3] = ["license.electron.txt", "libcef.so", "libcef.dll"];
const ELECTRON_RESOURCES: [&str; 3] = ["app.asar", "default_app.asar", "electron.asar"];
const EMBEDDED_FRAMEWORKS: [&str; 2] = ["electron framework.framework", "chromium embedded framework.framework"];
const APPS_WITH_ACCOUNT: [&str; 2] = ["arc", "dia"];

const FIREFOX_NAMES: [&str; 5] = ["firefox", "librewolf", "waterfox", "floorp", "zen"];
const CHROMIUM_NAMES: [&str; 10] =
    ["chrome", "chromium", "msedge", "edge", "brave", "vivaldi", "opera", "helium", "thorium", "cromite"];
// They can come before the name.
const MAKERS: [&str; 3] = ["google", "microsoft", "ungoogled"];

pub type Found = Result<Engine, &'static str>;

// What lies beside the program decides, because each package calls the program something else. The name only counts if
// nothing can be seen there, as with an AppImage.
#[cfg_attr(target_os = "linux", allow(dead_code))]
pub fn engine(program: &Path) -> Found {
    beside(program).unwrap_or_else(|| by_name(program).ok_or(OTHER))
}

pub fn beside(program: &Path) -> Option<Found> {
    let name = program.file_stem()?.to_str()?.to_lowercase();
    if PRIVATE_NAMES.contains(&&*name) {
        return Some(Err(FORGETS));
    }
    let contents = program.join("Contents");
    if contents.is_dir() {
        return if APPS_WITH_ACCOUNT.contains(&&*name) { Some(Err(NEEDS_ACCOUNT)) } else { in_app(&contents) };
    }
    let folder = program.parent()?;
    in_folder(folder).or_else(|| {
        // Chromium on Windows has its files in a folder for each version.
        let versions = folders(folder).into_iter().filter(|folder| is_version(folder));
        versions.rev().find_map(|folder| in_folder(&folder))
    })
}

fn in_app(contents: &Path) -> Option<Found> {
    let frameworks = folders(&contents.join("Frameworks"));
    let is_embedded = |folder: &PathBuf| EMBEDDED_FRAMEWORKS.contains(&&*name(folder));
    if frameworks.iter().any(is_embedded) {
        return Some(Err(ELECTRON));
    }
    in_folder(&contents.join("Resources")).or_else(|| {
        let of_framework = |framework: &PathBuf| {
            let versions = folders(&framework.join("Versions")).into_iter().rev();
            versions.chain([framework.clone()]).find_map(|version| in_folder(&version.join("Resources")))
        };
        frameworks.iter().find_map(of_framework)
    })
}

pub fn in_folder(folder: &Path) -> Option<Found> {
    let names: BTreeSet<String> = read_dir(folder).ok()?.flatten().map(|entry| name(&entry.path())).collect();
    let has = |name: &&str| names.contains(*name);
    if GECKO_FILES.iter().filter(|file| has(file)).count() > 1 {
        let is_private = PRIVATE_FOLDERS.iter().any(has);
        return Some(if is_private {
            Err(FORGETS)
        } else if is_other_gecko(folder) {
            Err(OTHER_GECKO)
        } else {
            Ok(Engine::Firefox)
        });
    }
    let is_electron = || {
        let resources = folder.join("resources");
        ELECTRON_FILES.iter().any(has)
            || has(&"resources") && ELECTRON_RESOURCES.iter().any(|file| resources.join(file).exists())
            || resources.join("app/package.json").exists()
    };
    let is_start =
        |name: &String| name == "icudtl.dat" || name == "snapshot_blob.bin" || name.starts_with("v8_context_snapshot");
    let is_chromium = names.iter().any(|name| name.ends_with(".pak")) && names.iter().any(is_start);
    is_chromium.then(|| if is_electron() { Err(ELECTRON) } else { Ok(Engine::Chromium) })
}

fn is_other_gecko(folder: &Path) -> bool {
    let Ok(about) = read_to_string(folder.join("application.ini")) else { return false };
    about.lines().filter_map(|line| line.trim().strip_prefix("ID=")).any(|id| id != FIREFOX_ID)
}

// Packages add words such as "bin", "beta" or the processor to the name.
pub fn by_name(program: &Path) -> Option<Engine> {
    let name = program.file_stem()?.to_str()?.to_lowercase();
    let mut words = name.split(|letter: char| !letter.is_alphanumeric()).filter(|word| !word.is_empty());
    let word = words.find(|word| !MAKERS.contains(word))?;
    if FIREFOX_NAMES.contains(&word) {
        Some(Engine::Firefox)
    } else {
        CHROMIUM_NAMES.contains(&word).then_some(Engine::Chromium)
    }
}

// Sorted, so that the newest version is usually the last one.
pub fn folders(folder: &Path) -> Vec<PathBuf> {
    let entries = read_dir(folder).into_iter().flatten().flatten().map(|entry| entry.path());
    let mut folders: Vec<_> = entries.filter(|path| path.is_dir()).collect();
    folders.sort();
    folders
}

fn is_version(folder: &Path) -> bool {
    let name = name(folder);
    name.contains('.') && name.split('.').all(|part| part.parse::<u32>().is_ok())
}

fn name(path: &Path) -> String {
    path.file_name().unwrap_or_default().to_string_lossy().to_lowercase()
}
