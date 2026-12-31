use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

#[cfg(not(any(target_os = "android", target_os = "ios")))]
use crate::engine::Found;

// A browser that can run on a folder of the app's own, beside the person's everyday one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Program {
    pub name: String,
    // On a Mac, the app's folder. For a Flatpak, the program that starts it.
    pub path: PathBuf,
    pub engine: Engine,
    // What starts it as a Flatpak: "run", the package's own options and its name. Empty for all others.
    pub flatpak: Vec<String>,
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

impl Program {
    // Without the browser's own arguments. A Flatpak only sees the folder if it's allowed to, which lasts for this run.
    pub fn command(&self, folder: &Path) -> Command {
        let mut command = Command::new(&self.path);
        if let Some((run, rest)) = self.flatpak.split_first() {
            let mut access = OsString::from("--filesystem=");
            access.push(folder.to_string_lossy().replace('\\', r"\\").replace(':', r"\:"));
            command.arg(run).arg(access).arg("--die-with-parent").args(rest);
        }
        command
    }
}

// One that opens web links, whether it's usable or not.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub(crate) struct Candidate {
    pub name: String,
    pub path: PathBuf,
    pub flatpak: Vec<String>,
    pub engine: Found,
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
impl Candidate {
    fn describe(&self) -> String {
        let Self { name, path, flatpak, engine } = self;
        let place = flatpak.last().map_or_else(|| path.display().to_string(), |id| format!("Flatpak {id}"));
        match engine {
            Ok(engine) => format!("{name} ({place}): {engine:?}"),
            Err(reason) => format!("{name} ({place}): no, {reason}"),
        }
    }
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
impl Programs {
    pub(crate) fn sort(default: Option<Candidate>, others: impl IntoIterator<Item = Candidate>) -> Self {
        let unusable_default =
            default.as_ref().filter(|default| default.engine.is_err()).map(|default| default.name.clone());
        let mut seen: Vec<Candidate> = Vec::new();
        for candidate in default.into_iter().chain(others) {
            let is_known =
                |known: &Candidate| known.path == candidate.path && known.flatpak.last() == candidate.flatpak.last();
            if !seen.iter().any(is_known) {
                seen.push(candidate);
            }
        }
        if seen.is_empty() {
            log::info!("no browser to sign in with: no program is registered for web links");
        } else if seen.iter().any(|candidate| candidate.engine.is_err()) {
            let list: Vec<_> = seen.iter().map(Candidate::describe).collect();
            log::info!("browsers to sign in with: {}", list.join("; "));
        }

        let mut usable: Vec<Program> = Vec::new();
        for Candidate { mut name, path, flatpak, engine } in seen {
            let Ok(engine) = engine else { continue };
            // Both can be there, with the same name.
            if !flatpak.is_empty() && usable.iter().any(|known| known.name == name) {
                name.push_str(" (Flatpak)");
            }
            usable.push(Program { name, path, engine, flatpak });
        }
        Self { usable, unusable_default }
    }
}
