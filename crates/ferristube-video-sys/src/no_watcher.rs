use anyhow::{Result, bail};

use crate::{Gpu, Viewer};

pub const CAN_WATCH: bool = false;

// There is never one on this system.
pub enum Watcher {}

impl Watcher {
    pub fn new(_: &Gpu, _: Viewer) -> Result<Self> {
        bail!("parts of the picture can't be watched on this system yet")
    }

    pub fn viewer(&self) -> &Viewer {
        match *self {}
    }

    pub fn change(&mut self, _: &Viewer) -> bool {
        match *self {}
    }

    pub fn forget(&mut self) {
        match *self {}
    }

    pub fn is_busy(&self) -> bool {
        match *self {}
    }

    pub fn is_lost(&self) -> bool {
        match *self {}
    }

    pub fn collect(&mut self) -> Result<()> {
        match *self {}
    }
}
