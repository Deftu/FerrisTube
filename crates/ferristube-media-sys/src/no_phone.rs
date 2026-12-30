use anyhow::Result;
use futures::channel::mpsc::{UnboundedReceiver, unbounded};

// A computer has none of what a phone has here.
pub struct Phone(());

impl Phone {
    pub fn open() -> (Self, UnboundedReceiver<bool>) {
        (Self(()), unbounded().1)
    }

    pub fn set_in_background(&self, _is_wanted: bool) -> Result<()> {
        Ok(())
    }

    pub fn has_small_window(&self) -> bool {
        false
    }

    pub fn set_small_window(&self, _video: Option<(u32, u32)>) -> Result<()> {
        Ok(())
    }

    pub fn shrink(&self) -> Result<()> {
        Ok(())
    }
}
