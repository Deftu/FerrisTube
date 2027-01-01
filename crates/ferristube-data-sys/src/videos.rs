use std::fs::{DirEntry, File, OpenOptions, TryLockError, read_dir};
use std::path::{Path, PathBuf};

use crate::left::{Left, Thing, Why};
use crate::listing::{Kind, Listing};
use crate::names::{DOWNLOADS, IN_USE, is_beside_videos, is_manifest, is_part_of_video, is_video};
use crate::places::Places;

// Where drives show up that can be taken out again.
const MOUNTS: [&str; 4] = ["/media", "/run/media", "/mnt", "/Volumes"];

// A folder that the app puts videos into.
#[derive(Clone, Debug)]
pub struct Root {
    pub folder: PathBuf,
    base: PathBuf,
    // Nobody else has anything in it. All others belong to the person, with whatever else is in them.
    is_usual: bool,
}

impl Root {
    // The usual one first, and each only once.
    pub fn all(places: &Places, chosen: Vec<PathBuf>) -> Vec<Self> {
        let usual = Self { folder: places.downloads(), base: places.data.base().to_owned(), is_usual: true };
        let mut known: Vec<_> = usual.folder.canonicalize().into_iter().collect();
        let mut roots = vec![usual];
        for folder in chosen {
            let real = folder.canonicalize().unwrap_or_else(|_| folder.clone());
            if !known.contains(&real) {
                known.push(real);
                roots.push(Self { base: folder.clone(), folder, is_usual: false });
            }
        }
        roots
    }

    // Why nothing in it can be deleted.
    pub fn stays(&self, places: &Places) -> Option<Why> {
        if self.is_usual {
            let link = places.data.inside(DOWNLOADS).link()?;
            return self.folder.exists().then_some(Why::LeadsElsewhere(link));
        }
        let is_missing = if cfg!(windows) {
            self.folder.ancestors().last().is_some_and(|drive| !drive.exists())
        } else {
            !self.folder.exists() && MOUNTS.iter().any(|mount| self.folder.starts_with(mount))
        };
        is_missing.then_some(Why::DriveMissing)
    }

    // Fails if another copy of the app uses the folder. As long as the file is open, none can start to.
    pub fn lock(&self) -> Result<Option<File>, ()> {
        let Ok(file) = OpenOptions::new().write(true).open(self.folder.join(IN_USE)) else { return Ok(None) };
        match file.try_lock() {
            Err(TryLockError::WouldBlock) => Err(()),
            // Some network drives have no locks.
            Ok(()) | Err(TryLockError::Error(_)) => Ok(Some(file)),
        }
    }

    // Returns how many videos there are. What is beside them goes into `beside`, as it's for later.
    pub fn list(&self, videos: &mut Listing, beside: &mut Listing) -> u32 {
        let entries = match read_dir(&self.folder) {
            Ok(entries) => entries,
            Err(error) => {
                videos.unread(self.folder.clone(), &error);
                return 0;
            }
        };
        let target = videos.target(&self.folder, &self.base, true);
        let later = beside.target(&self.folder, &self.base, false);
        let mut count = 0;
        for entry in entries.flatten() {
            let (name, kind) = (entry.file_name(), entry.file_type().ok());
            let (name, is_folder) = (name.to_str().unwrap_or_default(), kind.is_some_and(|kind| kind.is_dir()));
            let before = (videos.steps.len(), videos.left.len());
            if is_folder && is_video(name) {
                count += u32::from(list_video(&entry, target, videos));
                if before != (videos.steps.len(), videos.left.len()) {
                    continue;
                }
            }
            if kind.is_some_and(|kind| kind.is_file()) && is_beside_videos(name) {
                beside.push(later, entry.path(), Kind::File, size(&entry));
            } else if self.is_usual && kind.is_some_and(|kind| kind.is_symlink()) {
                beside.push(later, entry.path(), Kind::Link, 0);
            } else if self.is_usual {
                let what = Thing::Path(entry.path());
                videos.left.push(Left { what, bytes: size(&entry), count: 1, why: Why::NotOurs });
            }
        }
        if self.is_usual && videos.left.is_empty() {
            beside.push(later, self.folder.clone(), Kind::Folder, 0);
        }
        count
    }
}

// Returns whether the folder is one of a video.
fn list_video(folder: &DirEntry, target: usize, videos: &mut Listing) -> bool {
    let path = folder.path();
    let files: Vec<_> = match read_dir(&path) {
        Ok(files) => files.flatten().collect(),
        Err(error) => {
            videos.unread(path, &error);
            return false;
        }
    };
    let is_ours = |file: &&DirEntry| {
        let is_file = file.file_type().is_ok_and(|kind| kind.is_file());
        is_file && file.file_name().to_str().is_some_and(is_part_of_video)
    };
    let mut ours: Vec<_> = files.iter().filter(is_ours).collect();
    if ours.is_empty() && !files.is_empty() {
        return false;
    }
    ours.sort_by_key(|file| file.file_name().to_str().is_some_and(is_manifest));
    ours.iter().for_each(|file| videos.push(target, file.path(), Kind::File, size(file)));
    videos.push(target, path, Kind::Folder, 0);
    !ours.is_empty()
}

fn size(entry: &DirEntry) -> u64 {
    entry.metadata().map_or(0, |about| about.len())
}

pub fn folders(roots: &[Root]) -> impl Iterator<Item = &Path> {
    roots.iter().map(|root| root.folder.as_path())
}
