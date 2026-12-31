use std::collections::HashMap;
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{Error as IoError, ErrorKind, Read, Result as IoResult, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use log::Level;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, from_slice, from_value, to_vec};

use crate::comments::FILE as COMMENTS;
use crate::extras::{CAPTIONS, THUMBNAIL};
use crate::info::{CHANNEL, CHAPTER, SHEET, SUBJECT};
use crate::item::Damaged;
use crate::manifest::{Manifest, VERSION, is_plain_name};
use crate::problem::{Problem, ProblemKind};
use crate::video_id::VideoId;

const MANIFEST: &str = "manifest.json";
const ORDER: &str = "order.json";
const LOCK: &str = "in-use.lock";
const NEW: &str = "new";
const LARGEST_JSON: u64 = 64 << 20;

pub struct Store {
    root: PathBuf,
    // Two running apps would write into the same files.
    lock: Option<File>,
}

#[derive(Default)]
pub struct Loaded {
    pub manifests: Vec<Manifest>,
    pub damaged: Vec<Damaged>,
}

impl Store {
    pub fn new(root: PathBuf) -> Self {
        Self { root, lock: None }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn folder(&self, id: VideoId) -> Folder {
        Folder { root: self.root.clone(), path: self.root.join(id.folder_name()) }
    }

    pub fn lock(&mut self) -> Result<(), Problem> {
        if self.lock.is_some() {
            return Ok(());
        }
        let open = || {
            fs::create_dir_all(&self.root)?;
            OpenOptions::new().create(true).truncate(false).write(true).open(self.root.join(LOCK))
        };
        let file = open().map_err(|error| Problem::from_io(&error))?;
        match file.try_lock() {
            Ok(()) => self.lock = Some(file),
            Err(TryLockError::WouldBlock) => {
                return Err(Problem::new(ProblemKind::InUse, "FerrisTube is already using this folder."));
            }
            // Some network drives have no locks.
            Err(TryLockError::Error(error)) => log::warn!("locking the downloads folder: {error}"),
        }
        Ok(())
    }

    // Nothing is created if there is no folder yet.
    pub fn load(&mut self) -> Result<Loaded, Problem> {
        if !self.root.exists() {
            return Ok(Loaded::default());
        }
        self.lock()?;
        let mut loaded = Loaded::default();
        for entry in fs::read_dir(&self.root).map_err(|error| Problem::from_io(&error))? {
            let Ok(entry) = entry else { continue };
            let Some(id) = entry.file_name().to_str().and_then(VideoId::from_folder_name) else { continue };
            let folder = self.folder(id);
            match folder.read_manifest(id) {
                Ok(manifest) => loaded.manifests.push(manifest),
                Err(problem) => {
                    id.note(Level::Warn, format_args!("{problem}"));
                    loaded.damaged.push(Damaged { id, folder: folder.path, problem });
                }
            }
        }
        let order: Vec<VideoId> = read_json(&self.root.join(ORDER)).unwrap_or_else(|error| {
            if error.kind() != ErrorKind::NotFound {
                log::warn!("reading the order of the downloads: {error}");
            }
            Vec::new()
        });
        let place = |id| order.iter().position(|&other| other == id).unwrap_or(usize::MAX);
        loaded.manifests.sort_by_cached_key(|manifest| (place(manifest.id), manifest.added));
        Ok(loaded)
    }
}

pub fn write_order(root: &Path, order: &[VideoId]) -> Result<(), Problem> {
    write_json(&root.join(ORDER), &order).map_err(|error| Problem::from_io(&error))
}

#[derive(Clone, Debug)]
pub struct Folder {
    root: PathBuf,
    path: PathBuf,
}

impl Folder {
    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn create(&self) -> Result<(), Problem> {
        match fs::create_dir(&self.path) {
            Err(error) if error.kind() != ErrorKind::AlreadyExists => Err(Problem::from_io(&error)),
            _ => self.check(),
        }
    }

    // Links and junctions could lead writing and deleting out of the downloads folder.
    fn check(&self) -> Result<(), Problem> {
        let is_inside = || {
            let is_folder = fs::symlink_metadata(&self.path)?.is_dir();
            IoResult::Ok(is_folder && self.path.canonicalize()?.parent() == Some(&self.root.canonicalize()?))
        };
        match is_inside() {
            Ok(true) => Ok(()),
            Ok(false) => Err(outside()),
            Err(error) => Err(Problem::from_io(&error)),
        }
    }

    pub fn file(&self, name: &str) -> Result<PathBuf, Problem> {
        self.check()?;
        self.file_in_checked(name)
    }

    fn file_in_checked(&self, name: &str) -> Result<PathBuf, Problem> {
        let path = self.path.join(name);
        let is_link = fs::symlink_metadata(&path).is_ok_and(|metadata| !metadata.is_file());
        if is_link || !is_plain_name(name) { Err(outside()) } else { Ok(path) }
    }

    fn read_manifest(&self, id: VideoId) -> Result<Manifest, Problem> {
        let damaged = || Problem::new(ProblemKind::Damaged, "The information saved with this download is damaged.");
        let mut value: Value = match read_json(&self.file(MANIFEST)?) {
            Ok(value) => value,
            Err(error) => {
                id.note(Level::Warn, format_args!("{error}"));
                return Err(damaged());
            }
        };
        let is_first = match value["version"].as_u64() {
            Some(version) if version > u64::from(VERSION) => {
                let message = "A newer version of FerrisTube made this download.";
                return Err(Problem::new(ProblemKind::NewerVersion, message));
            }
            version => version == Some(1),
        };
        if is_first {
            Manifest::adopt_first_version(&mut value).ok_or_else(damaged)?;
        }
        let manifest = from_value(value).ok().filter(|manifest: &Manifest| manifest.is_sound(id));
        let mut manifest = manifest.ok_or_else(damaged)?;
        manifest.info.edit().check();
        if is_first {
            manifest.extras_size = self.size_of(&manifest);
        }
        Ok(manifest)
    }

    pub fn write_manifest(&self, manifest: &Manifest) -> Result<(), Problem> {
        write_json(&self.file(MANIFEST)?, manifest).map_err(|error| Problem::from_io(&error))
    }

    // Replaces it at once, so that whoever reads the old one gets all of it.
    pub fn write_file(&self, name: &str, bytes: &[u8]) -> Result<(), Problem> {
        let path = self.file(name)?;
        let new = path.with_extension(NEW);
        let written = fs::write(&new, bytes).and_then(|()| fs::rename(new, path));
        written.map_err(|error| Problem::from_io(&error))
    }

    // Everything but the video and the sound, in bytes.
    pub fn size_of(&self, manifest: &Manifest) -> u64 {
        manifest.extras().map(|name| self.path.join(name).metadata().map_or(0, |metadata| metadata.len())).sum()
    }

    // The ones that are there. A link could lead anywhere, so it doesn't count.
    pub fn files<'a>(&self, names: impl Iterator<Item = &'a str>) -> Result<HashMap<String, PathBuf>, Problem> {
        self.check()?;
        let found = names.filter_map(|name| {
            let path = self.file_in_checked(name).ok().filter(|path| path.is_file())?;
            Some((name.to_owned(), path))
        });
        Ok(found.collect())
    }

    pub fn write_json(&self, name: &str, value: &impl Serialize) -> Result<(), Problem> {
        write_json(&self.file(name)?, value).map_err(|error| Problem::from_io(&error))
    }

    pub fn read_json<T: DeserializeOwned>(&self, name: &str) -> Result<T, Problem> {
        read_json(&self.file(name)?).map_err(|error| Problem::from_io(&error))
    }

    // Cuts off what isn't known to be good and continues after it.
    pub fn open_media(&self, name: &str, saved: u64) -> Result<(File, u64), Problem> {
        let open = |path| {
            let mut file = OpenOptions::new().create(true).truncate(false).write(true).open(path)?;
            let saved = saved.min(file.metadata()?.len());
            file.set_len(saved)?;
            file.seek(SeekFrom::Start(saved))?;
            IoResult::Ok((file, saved))
        };
        open(self.file(name)?).map_err(|error| Problem::from_io(&error))
    }

    pub fn remove_file(&self, name: &str) -> Result<(), Problem> {
        delete(&self.file(name)?)
    }

    // Also what isn't known, so only for one whose manifest can't say.
    pub fn discard(&self) -> Result<(), Problem> {
        self.check()?;
        for entry in fs::read_dir(&self.path).map_err(|error| Problem::from_io(&error))?.flatten() {
            delete(&self.file_in_checked(&entry.file_name().to_string_lossy())?)?;
        }
        fs::remove_dir(&self.path).map_err(|error| Problem::from_io(&error))
    }

    // Everything is looked at before anything is deleted.
    pub fn remove(&self, manifest: &Manifest) -> Result<(), Problem> {
        if !self.path.exists() {
            return Ok(());
        }
        self.check()?;
        let names = manifest.files().chain([MANIFEST]);
        let mut paths = names.map(|name| self.file_in_checked(name)).collect::<Result<Vec<_>, _>>()?;
        // A crash can leave some that the manifest doesn't know yet.
        for entry in fs::read_dir(&self.path).map_err(|error| Problem::from_io(&error))?.flatten() {
            if entry.file_name().to_str().is_some_and(is_own_name) {
                paths.push(self.file_in_checked(&entry.file_name().to_string_lossy())?);
            }
        }
        paths.iter().try_for_each(|path| delete(path))?;
        delete(&self.path.join(MANIFEST).with_extension(NEW))?;
        // It stays if someone put files of their own in it.
        if let Err(error) = fs::remove_dir(&self.path) {
            log::info!("keeping the folder of a removed download: {error}");
        }
        Ok(())
    }
}

// What this app calls the files beside the video and the sound.
fn is_own_name(name: &str) -> bool {
    let Some((name, extension)) = name.split_once('.') else { return false };
    let is_numbered = name.rsplit_once('-').is_some_and(|(kind, number)| {
        [CHANNEL, CHAPTER, SUBJECT, SHEET, CAPTIONS].contains(&kind) && number.bytes().all(|byte| byte.is_ascii_digit())
    });
    let is_ours = is_numbered || name == THUMBNAIL || COMMENTS.strip_suffix(".json") == Some(name);
    is_ours && ["jpg", "png", "webp", "json", NEW].contains(&extension)
}

fn outside() -> Problem {
    Problem::new(ProblemKind::Disk, "This download's folder leads somewhere else, so it was left alone.")
}

fn delete(path: &Path) -> Result<(), Problem> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != ErrorKind::NotFound => Err(Problem::from_io(&error)),
        _ => Ok(()),
    }
}

fn read_json<T: DeserializeOwned>(path: &Path) -> IoResult<T> {
    let mut bytes = Vec::new();
    File::open(path)?.take(LARGEST_JSON).read_to_end(&mut bytes)?;
    from_slice(&bytes).map_err(IoError::from)
}

fn write_json(path: &Path, value: &impl Serialize) -> IoResult<()> {
    let new = path.with_extension(NEW);
    let mut file = File::create(&new)?;
    file.write_all(&to_vec(value)?)?;
    // A crash right after the rename could leave an empty file.
    file.sync_all()?;
    drop(file);
    fs::rename(new, path)
}
