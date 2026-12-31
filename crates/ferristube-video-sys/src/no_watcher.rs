use std::convert::Infallible;

use anyhow::{Result, bail};

use crate::{Gpu, Viewer};

pub const CAN_WATCH: bool = false;

// There is never one on this system. The field is private, or the compiler would warn everywhere else that whatever
// follows after one can't be reached.
pub struct Watcher(Infallible);

impl Watcher {
    pub fn new(_: &Gpu, _: Viewer) -> Result<Self> {
        bail!("parts of the picture can't be watched on this system yet")
    }

    pub fn viewer(&self) -> &Viewer {
        match self.0 {}
    }

    pub fn change(&mut self, _: &Viewer) -> bool {
        match self.0 {}
    }

    pub fn forget(&mut self) {
        match self.0 {}
    }

    pub fn is_busy(&self) -> bool {
        match self.0 {}
    }

    pub fn is_lost(&self) -> bool {
        match self.0 {}
    }

    pub fn collect(&mut self) -> Result<()> {
        match self.0 {}
    }
}
