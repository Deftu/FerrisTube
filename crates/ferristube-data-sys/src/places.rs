use std::fs::{remove_dir, symlink_metadata};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, Result};
use directories::{BaseDirs, ProjectDirs, UserDirs};

use crate::names::{CACHE, DOWNLOADS, LOGS, SETTINGS, SIGN_IN, VOICE};
use crate::vault::{SystemVault, Vault};

// Beside the program, it keeps everything but the sign-in in a folder there.
const PORTABLE: &str = "portable.txt";
const PORTABLE_DATA: &str = "data";
const SCREENSHOTS: &str = "FerrisTube";
// What macOS itself keeps for each app, by the name in the app's bundle.
const TRACES: [&str; 5] = [
    "Preferences/dev.deftu.FerrisTube.plist",
    "Saved Application State/dev.deftu.FerrisTube.savedState",
    "HTTPStorages/dev.deftu.FerrisTube",
    "WebKit/dev.deftu.FerrisTube",
    "Caches/dev.deftu.FerrisTube",
];

// A folder or file that belongs to the app alone.
#[derive(Clone, Debug)]
pub struct Own {
    // The system's or the person's. It may be a link, as that's how they've set up their computer.
    base: PathBuf,
    path: PathBuf,
}

impl Own {
    fn new(base: impl Into<PathBuf>, inside: impl AsRef<Path>) -> Self {
        let base = base.into();
        Self { path: base.join(inside), base }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub(crate) fn base(&self) -> &Path {
        &self.base
    }

    pub(crate) fn inside(&self, name: impl AsRef<Path>) -> Self {
        Self { base: self.base.clone(), path: self.path.join(name) }
    }

    // Where a link leads that is on the way from the base to this, or this itself.
    pub(crate) fn link(&self) -> Option<PathBuf> {
        link_between(&self.base, &self.path)
    }

    // And those around it that are empty then. Others can have something in the outer ones.
    pub(crate) fn remove_if_empty(&self) {
        if self.link().is_some() {
            return;
        }
        let inside = self.path.ancestors().take_while(|folder| *folder != self.base);
        for folder in inside {
            match remove_dir(folder) {
                Err(error) if folder.exists() => {
                    log::info!("a folder stays: {error}");
                    return;
                }
                _ => {}
            }
        }
    }
}

// The first link on the way, and where it leads. `base` itself isn't looked at.
pub fn link_between(base: &Path, path: &Path) -> Option<PathBuf> {
    let on_the_way: Vec<_> = path.ancestors().take_while(|folder| *folder != base).collect();
    on_the_way.into_iter().rev().find_map(|folder| {
        let is_link = symlink_metadata(folder).is_ok_and(|about| about.is_symlink());
        is_link.then(|| folder.read_link().unwrap_or_else(|_| folder.to_owned()))
    })
}

// Where one copy of the app keeps what it saves.
#[derive(Clone)]
pub struct Places {
    pub config: Own,
    pub data: Own,
    pub cache: Own,
    pub(crate) traces: Vec<Own>,
    // The person's own. Nothing if the system has no folder for pictures.
    pub(crate) screenshots: Option<PathBuf>,
    pub(crate) vault: Arc<dyn Vault>,
}

impl Places {
    // Of a copy that was installed.
    pub fn installed() -> Result<Self> {
        let project = ProjectDirs::from("dev", "Deftu", "Ferristube").context("no home folder found")?;
        let system = BaseDirs::new().context("no home folder found")?;
        let own = |base: &Path, path: &Path| -> Result<Own> {
            Ok(Own::new(base, path.strip_prefix(base).context("the system's folders don't fit together")?))
        };
        let library = cfg!(target_os = "macos").then(|| system.home_dir().join("Library"));
        Ok(Self {
            config: own(system.config_dir(), project.config_dir())?,
            data: own(system.data_local_dir(), project.data_local_dir())?,
            cache: own(system.cache_dir(), project.cache_dir())?,
            traces: library.iter().flat_map(|library| TRACES.map(|trace| Own::new(library, trace))).collect(),
            screenshots: UserDirs::new().and_then(|user| Some(user.picture_dir()?.join(SCREENSHOTS))),
            vault: Arc::new(SystemVault::default()),
        })
    }

    // Of the copy with this program, which can be a portable one.
    pub fn of(program: &Path) -> Result<Self> {
        let installed = Self::installed()?;
        if !program.with_file_name(PORTABLE).is_file() {
            return Ok(installed);
        }
        let folder = program.parent().context("the program isn't in a folder")?;
        Ok(Self::beside(folder, installed.screenshots, installed.vault))
    }

    // Of a portable copy in this folder.
    pub fn beside(folder: &Path, screenshots: Option<PathBuf>, vault: Arc<dyn Vault>) -> Self {
        let data = Own::new(folder, PORTABLE_DATA);
        Self { config: data.clone(), cache: data.inside(CACHE), data, traces: Vec::new(), screenshots, vault }
    }

    // Everything in one folder, laid out as on Windows, for trying it with made-up data.
    pub fn below(folder: &Path, vault: Arc<dyn Vault>) -> Self {
        let (roaming, local) = (folder.join("Roaming"), folder.join("Local"));
        Self {
            config: Own::new(roaming, "Deftu/Ferristube/config"),
            data: Own::new(&local, "Deftu/Ferristube/data"),
            cache: Own::new(local, "Deftu/Ferristube/cache"),
            traces: Vec::new(),
            screenshots: Some(folder.join("Pictures").join(SCREENSHOTS)),
            vault,
        }
    }

    pub fn is_portable(&self) -> bool {
        self.config.path() == self.data.path() && self.cache.path().starts_with(self.data.path())
    }

    pub fn settings(&self) -> PathBuf {
        self.config.path().join(SETTINGS)
    }

    pub fn sign_in(&self) -> PathBuf {
        self.data.path().join(SIGN_IN)
    }

    pub fn voice(&self) -> PathBuf {
        self.data.path().join(VOICE)
    }

    pub fn logs(&self) -> PathBuf {
        self.data.path().join(LOGS)
    }

    // Unless the person has chosen another one.
    pub fn downloads(&self) -> PathBuf {
        self.data.path().join(DOWNLOADS)
    }
}
