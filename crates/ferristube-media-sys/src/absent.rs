use std::path::PathBuf;

use anyhow::{Result, bail};
use futures::channel::mpsc::UnboundedReceiver;
use raw_window_handle::HasWindowHandle;

use crate::{Media, Picture, Press};

pub struct Controls;

impl Controls {
    pub const IS_SUPPORTED: bool = false;

    pub fn start(_: Option<&dyn HasWindowHandle>, _: PathBuf) -> Result<(Self, UnboundedReceiver<Press>)> {
        bail!("this system has no media controls")
    }

    pub fn show(&self, _: Media) {}

    pub fn show_picture(&self, _: Option<Picture>) {}

    pub fn clear(&self) {}
}
