use std::fs::{read_dir, remove_dir, remove_file, set_permissions, symlink_metadata};
use std::io::{Error, ErrorKind, Result};
use std::path::{Path, PathBuf};

use crate::left::{Left, Thing, Why};
use crate::places::{Own, link_between};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    File,
    // Only the link itself goes, never what it leads to.
    Link,
    Folder,
}

// One thing to delete.
#[derive(Debug)]
pub struct Step {
    pub path: PathBuf,
    pub kind: Kind,
    pub bytes: u64,
    // Its place in `Listing::targets`.
    pub target: usize,
}

// What the steps belong to, for whoever hears about it.
pub struct Target {
    pub place: PathBuf,
    // From here on, a link on the way to a file means that the file isn't ours.
    pub base: PathBuf,
    pub is_videos: bool,
}

// What has to be deleted, in that order: a folder comes after everything in it.
#[derive(Default)]
pub struct Listing {
    pub steps: Vec<Step>,
    pub targets: Vec<Target>,
    // Known from the start to stay.
    pub left: Vec<Left>,
}

impl Listing {
    pub fn bytes(&self) -> u64 {
        self.steps.iter().map(|step| step.bytes).sum()
    }

    pub fn places(&self) -> Vec<PathBuf> {
        let used = |index: usize| self.steps.iter().any(|step| step.target == index);
        let targets = self.targets.iter().enumerate().filter(|(index, _)| used(*index));
        targets.map(|(_, target)| target.place.clone()).collect()
    }

    pub fn target(&mut self, place: &Path, base: &Path, is_videos: bool) -> usize {
        self.targets.push(Target { place: place.to_owned(), base: base.to_owned(), is_videos });
        self.targets.len() - 1
    }

    pub fn push(&mut self, target: usize, path: PathBuf, kind: Kind, bytes: u64) {
        self.steps.push(Step { path, kind, bytes, target });
    }

    pub fn append(&mut self, other: Self) {
        let before = self.targets.len();
        self.steps.extend(other.steps.into_iter().map(|step| Step { target: before + step.target, ..step }));
        self.targets.extend(other.targets);
        self.left.extend(other.left);
    }

    pub fn leads_elsewhere(&mut self, own: &Own) -> bool {
        let Some(to) = own.link() else { return false };
        if own.path().exists() {
            let what = Thing::Path(own.path().to_owned());
            self.left.push(Left { what, bytes: 0, count: 1, why: Why::LeadsElsewhere(to) });
        }
        true
    }

    // Something of the app's with all that is in it, but without the folders in `kept`.
    pub fn tree(&mut self, own: &Own, kept: &[PathBuf]) {
        let root = own.path();
        let Some(kept) = kept_in(root, kept) else {
            let what = Thing::Path(root.to_owned());
            return self.left.push(Left { what, bytes: 0, count: 1, why: Why::NotOurs });
        };
        let target = self.target(root, own.base(), false);
        let (mut waiting, mut folders) = (vec![root.to_owned()], Vec::new());
        while let Some(path) = waiting.pop() {
            if kept.contains(&path) {
                continue;
            }
            match symlink_metadata(&path) {
                Ok(about) if about.is_symlink() => self.push(target, path, Kind::Link, 0),
                Ok(about) if about.is_dir() => match read_dir(&path) {
                    Ok(entries) => {
                        waiting.extend(entries.flatten().map(|entry| entry.path()));
                        folders.push(path);
                    }
                    Err(error) => self.unread(path, &error),
                },
                Ok(about) => self.push(target, path, Kind::File, about.len()),
                Err(error) if error.kind() == ErrorKind::NotFound => {}
                Err(error) => self.unread(path, &error),
            }
        }
        folders.retain(|folder| !kept.iter().any(|kept| kept.starts_with(folder)));
        folders.into_iter().rev().for_each(|folder| self.push(target, folder, Kind::Folder, 0));
    }

    pub fn unread(&mut self, path: PathBuf, error: &Error) {
        if error.kind() != ErrorKind::NotFound {
            self.left.push(Left { what: Thing::Path(path), bytes: 0, count: 1, why: Why::of(error) });
        }
    }

    pub fn remove(&self, step: &Step) -> Result<()> {
        let Step { path, kind, target, .. } = step;
        // Somebody can have put a link on the way since it was listed.
        let base = self.targets.get(*target).map(|target| target.base.as_path());
        if base.zip(path.parent()).is_none_or(|(base, folder)| link_between(base, folder).is_some()) {
            return Err(Error::other("it leads somewhere else now"));
        }
        let removed = match kind {
            Kind::File => remove_file(path),
            Kind::Link => remove_file(path).or_else(|_| remove_dir(path)),
            Kind::Folder => remove_dir(path).or_else(|error| remove_closed(path, error)),
        };
        removed.or_else(|error| if error.kind() == ErrorKind::NotFound { Ok(()) } else { Err(error) })
    }
}

// Windows deletes files that are only for reading, but no such folders.
#[expect(clippy::permissions_set_readonly_false, reason = "on Windows, it's only a mark on this one folder")]
fn remove_closed(folder: &Path, error: Error) -> Result<()> {
    let about = symlink_metadata(folder)?;
    let mut permissions = about.permissions();
    if !cfg!(windows) || !about.is_dir() || !permissions.readonly() {
        return Err(error);
    }
    permissions.set_readonly(false);
    set_permissions(folder, permissions)?;
    remove_dir(folder)
}

// Those below `root`, under the names that looking through `root` gives them. Nothing if all of it has to be kept.
fn kept_in(root: &Path, kept: &[PathBuf]) -> Option<Vec<PathBuf>> {
    let Ok(real) = root.canonicalize() else { return Some(Vec::new()) };
    let mut inside = Vec::new();
    for folder in kept.iter().filter_map(|folder| folder.canonicalize().ok()) {
        match folder.strip_prefix(&real) {
            Ok(rest) if rest.as_os_str().is_empty() => return None,
            Ok(rest) => inside.push(root.join(rest)),
            Err(_) => {}
        }
    }
    Some(inside)
}
