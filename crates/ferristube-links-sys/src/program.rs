use std::path::{Path, PathBuf};

// A browser that can run on a folder of the app's own, beside the person's everyday one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Program {
    pub name: String,
    // On a Mac, the app's folder.
    pub path: PathBuf,
    pub engine: Engine,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Engine {
    Firefox,
    Chromium,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Programs {
    // The person's default comes first.
    pub usable: Vec<Program>,
    // Their default, if it isn't usable.
    pub unusable_default: Option<String>,
}

const FIREFOX: [&str; 5] = ["firefox", "librewolf", "waterfox", "floorp", "zen"];
const FIREFOX_ELSEWHERE: [&str; 6] = [
    "firefox-esr",
    "firefox-bin",
    "firefox-developer-edition",
    "firefox developer edition",
    "zen-browser",
    "zen browser",
];
const CHROMIUM: [&str; 6] = ["chrome", "msedge", "brave", "vivaldi", "opera", "chromium"];
// Where Linux and a Mac call them something else.
const CHROMIUM_ELSEWHERE: [&str; 13] = [
    "google-chrome",
    "google-chrome-stable",
    "google chrome",
    "microsoft-edge",
    "microsoft-edge-stable",
    "microsoft edge",
    "brave-browser",
    "brave-browser-stable",
    "brave browser",
    "vivaldi-stable",
    "vivaldi-bin",
    "chromium-browser",
    "opera-stable",
];

impl Engine {
    // By the name of the program. A portable one has a starter with another name, which brings its own folder.
    pub fn of(program: &Path) -> Option<Self> {
        let name = program.file_stem()?.to_str()?.to_lowercase();
        // Opera registers a starter that passes its arguments on.
        let is_opera = name == "launcher"
            && program.parent().is_some_and(|folder| folder.to_string_lossy().to_lowercase().contains("opera"));
        if FIREFOX.contains(&&*name) || FIREFOX_ELSEWHERE.contains(&&*name) {
            Some(Self::Firefox)
        } else if is_opera || CHROMIUM.contains(&&*name) || CHROMIUM_ELSEWHERE.contains(&&*name) {
            Some(Self::Chromium)
        } else {
            None
        }
    }
}

impl Programs {
    // Both with the browser's name, and its program if it has one that can be started directly.
    #[cfg_attr(target_os = "android", allow(dead_code))]
    pub(crate) fn sort(
        default: Option<(String, Option<PathBuf>)>,
        others: impl IntoIterator<Item = (String, Option<PathBuf>)>,
    ) -> Self {
        let read = |(name, path): (String, Option<PathBuf>)| {
            let path = path.filter(|path| path.exists())?;
            Some(Program { name, engine: Engine::of(&path)?, path })
        };
        let default_name = default.as_ref().map(|(name, _)| name.clone());
        let default = default.and_then(read);
        let unusable_default = default_name.filter(|_| default.is_none());
        let mut usable: Vec<Program> = Vec::new();
        for program in default.into_iter().chain(others.into_iter().filter_map(read)) {
            if usable.iter().all(|known| known.path != program.path) {
                usable.push(program);
            }
        }
        Self { usable, unusable_default }
    }
}
