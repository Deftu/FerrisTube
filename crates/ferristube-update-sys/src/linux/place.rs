use std::ffi::OsStr;
use std::fs::{metadata, read_dir};
use std::path::{Path, PathBuf};

use ferristube_update::Kind;

use crate::access::can_write;
use crate::copy::marker;
use crate::work::can_make;

const PROGRAM: &str = "bin/ferristube";
// Nobody else has files in these.
pub const OWN_FOLDERS: [&str; 2] = ["lib/ferristube", "share/licenses/dev.deftu.FerrisTube"];

#[derive(Clone, Debug, PartialEq)]
pub enum Place {
    // An AppImage, by its file.
    Image(PathBuf),
    // The folder that has `bin`. It can have other programs too.
    Folder(PathBuf),
    // Where this program may change nothing.
    Fixed,
}

impl Place {
    // `Fixed` if nothing may be written there, which takes a few tries.
    pub fn find(program: &Path, image: Option<&OsStr>, mount: Option<&OsStr>) -> Option<Self> {
        Self::locate(program, image, mount).map(Self::if_free)
    }

    // `image` and `mount` are what an AppImage tells its program.
    pub fn locate(program: &Path, image: Option<&OsStr>, mount: Option<&OsStr>) -> Option<Self> {
        let program = program.canonicalize().ok()?;
        let folder = program.parent()?;
        if marker(folder)? != "tar" {
            return None;
        }
        // Other AppImages hand theirs down to the programs that they start.
        let is_mounted = mount.is_some_and(|mount| {
            !mount.is_empty() && Path::new(mount).canonicalize().is_ok_and(|mount| program.starts_with(mount))
        });
        if is_mounted {
            let image = image.and_then(|image| Path::new(image).canonicalize().ok()).filter(|image| image.is_file());
            return Some(image.map_or(Self::Fixed, Self::Image));
        }
        let root = folder.parent()?;
        Some(if root.join(PROGRAM) == program { Self::Folder(root.to_owned()) } else { Self::Fixed })
    }

    fn if_free(self) -> Self {
        let is_free = match &self {
            // Names that aren't text can't be written down.
            Self::Image(image) => image.to_str().is_some() && image.parent().is_some_and(can_make),
            Self::Folder(root) => {
                root.to_str().is_some()
                    && can_make(root)
                    && ["bin", "lib", "share"].iter().all(|folder| can_write(&root.join(folder)))
            }
            Self::Fixed => false,
        };
        if is_free { self } else { Self::Fixed }
    }

    pub fn kind(&self) -> Option<Kind> {
        // There are no packages for other processors.
        if !cfg!(target_arch = "x86_64") {
            return None;
        }
        match self {
            Self::Image(_) => Some(Kind::LinuxAppImage),
            Self::Folder(_) => Some(Kind::LinuxTar),
            Self::Fixed => None,
        }
    }

    // The new version is about as large as this one.
    pub fn room_to_install(&self) -> u64 {
        let size = |path: &Path| metadata(path).map_or(0, |file| file.len());
        match self {
            Self::Image(image) => size(image),
            Self::Folder(root) => {
                let libraries = read_dir(root.join(OWN_FOLDERS[0])).into_iter().flatten().flatten();
                size(&root.join(PROGRAM)) + libraries.map(|library| size(&library.path())).sum::<u64>()
            }
            Self::Fixed => 0,
        }
    }

    pub fn root(&self) -> Option<&Path> {
        match self {
            Self::Image(image) => image.parent(),
            Self::Folder(root) => Some(root),
            Self::Fixed => None,
        }
    }

    // What's started. Also the last thing to be replaced.
    pub fn program(&self) -> Option<PathBuf> {
        match self {
            Self::Image(image) => image.file_name().map(PathBuf::from),
            Self::Folder(_) => Some(PROGRAM.into()),
            Self::Fixed => None,
        }
    }

    // On the same drive, so that moving is only a change of names.
    pub fn work(&self) -> Option<PathBuf> {
        match self {
            Self::Image(image) => {
                Some(image.with_file_name(format!(".{}.update", image.file_name()?.to_string_lossy())))
            }
            Self::Folder(root) => Some(root.join(".ferristube-update")),
            Self::Fixed => None,
        }
    }
}
