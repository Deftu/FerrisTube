use std::fs::{File, create_dir_all, read_dir, remove_file, rename};
use std::io::{ErrorKind, Result as IoResult, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use fs4::available_space;

use crate::destination::{Destination, Incoming, Loaded};
use crate::list::NAME_START;
use crate::package::Package;
use crate::problem::{Problem, ProblemKind};

// Windows runs badly on a drive that is completely full.
const KEPT_FREE: u64 = 200 << 20;

pub type FreeSpace = Arc<dyn Fn(&Path) -> IoResult<u64> + Send + Sync>;

// Keeps one package as a file. Deletes other files of its folder that are named like one.
pub struct PackageFolder {
    folder: PathBuf,
    // What installing needs besides the package itself.
    room_to_install: u64,
    pub free: FreeSpace,
}

impl PackageFolder {
    pub fn new(folder: PathBuf, room_to_install: u64) -> Self {
        Self { folder, room_to_install, free: Arc::new(|folder| available_space(folder)) }
    }

    fn check_room(&self, package: &Package) -> Result<(), Problem> {
        let needed = package.size.saturating_add(self.room_to_install).saturating_add(KEPT_FREE);
        match (self.free)(&self.folder) {
            Ok(free) if free < needed => {
                let kind = ProblemKind::NoRoom { missing: Some(needed - free) };
                Err(Problem::new(kind, format!("{free} bytes are free, {needed} are needed")))
            }
            Ok(_) => Ok(()),
            // Some network drives don't say. A write that doesn't fit still fails cleanly.
            Err(error) => {
                log::warn!("reading the free space for an update: {error}");
                Ok(())
            }
        }
    }
}

impl Destination for PackageFolder {
    fn find(&self, package: &Package) -> Option<Loaded> {
        let path = self.folder.join(&package.file);
        package.open(&path).ok().map(|_| Loaded::File(path))
    }

    fn begin(&self, package: &Package) -> Result<Box<dyn Incoming>, Problem> {
        create_dir_all(&self.folder).map_err(Problem::disk)?;
        self.clear();
        self.check_room(package)?;
        // A download that was just stopped may still be about to delete its own file.
        static COUNT: AtomicU64 = AtomicU64::new(0);
        let count = COUNT.fetch_add(1, Ordering::Relaxed);
        let path = self.folder.join(format!("{}.{count}.partial", package.file));
        let file = File::create(&path).map_err(Problem::disk)?;
        Ok(Box::new(Partial { file, path, target: self.folder.join(&package.file), is_finished: false }))
    }

    fn clear(&self) {
        let remove = || {
            for entry in read_dir(&self.folder)? {
                let entry = entry?;
                let is_ours = entry.file_name().to_str().is_some_and(|name| name.starts_with(NAME_START));
                if is_ours && entry.file_type()?.is_file() {
                    remove_file(entry.path())?;
                }
            }
            IoResult::Ok(())
        };
        match remove() {
            Err(error) if error.kind() != ErrorKind::NotFound => log::warn!("deleting old packages: {error}"),
            _ => {}
        }
    }
}

struct Partial {
    file: File,
    path: PathBuf,
    target: PathBuf,
    is_finished: bool,
}

impl Write for Partial {
    fn write(&mut self, bytes: &[u8]) -> IoResult<usize> {
        self.file.write(bytes)
    }

    fn flush(&mut self) -> IoResult<()> {
        self.file.flush()
    }
}

impl Incoming for Partial {
    fn finish(mut self: Box<Self>) -> Result<Loaded, Problem> {
        // Otherwise a power cut can leave an empty file under the right name.
        self.file.sync_all().map_err(Problem::disk)?;
        rename(&self.path, &self.target).map_err(Problem::disk)?;
        self.is_finished = true;
        Ok(Loaded::File(self.target.clone()))
    }
}

impl Drop for Partial {
    fn drop(&mut self) {
        if !self.is_finished {
            let _ = remove_file(&self.path);
        }
    }
}
