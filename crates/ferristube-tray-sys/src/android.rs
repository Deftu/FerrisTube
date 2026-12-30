use anyhow::{Result, bail};
use futures::channel::mpsc::UnboundedReceiver;

use crate::{Labels, Pick, TrayIcon};

// Phones have no place for it.
pub struct Tray;

impl Tray {
    pub const IS_SUPPORTED: bool = false;

    pub fn show(_: &Labels, _: TrayIcon) -> Result<(Self, UnboundedReceiver<Pick>)> {
        bail!("there is no place for an icon")
    }

    pub fn set_icon(&self, _: TrayIcon) -> Result<()> {
        Ok(())
    }
}
