use std::io::Result as IoResult;
use std::path::Path;
use std::sync::Arc;

use fs4::available_space;

use crate::problem::Problem;

const KEPT_FREE: u64 = 200 << 20;

// Says how many bytes are free where a folder is.
pub type FreeSpace = Arc<dyn Fn(&Path) -> IoResult<u64> + Send + Sync>;

#[derive(Clone)]
pub struct Disk {
    pub free: FreeSpace,
    // Windows runs badly on a drive that is completely full.
    pub kept_free: u64,
}

impl Default for Disk {
    fn default() -> Self {
        Self { free: Arc::new(|folder| available_space(folder)), kept_free: KEPT_FREE }
    }
}

impl Disk {
    pub(crate) fn check(&self, folder: &Path, needed: u64) -> Result<(), Problem> {
        match (self.free)(folder) {
            Ok(free) if free < needed.saturating_add(self.kept_free) => {
                Err(Problem::disk_full(needed, free.saturating_sub(self.kept_free)))
            }
            Ok(_) => Ok(()),
            // Some network drives don't say. A write that doesn't fit still fails cleanly.
            Err(error) => {
                log::warn!("reading the free space: {error}");
                Ok(())
            }
        }
    }
}
