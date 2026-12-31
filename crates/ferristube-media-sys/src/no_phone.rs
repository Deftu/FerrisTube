use anyhow::Result;
use ferristube_video_sys::Texture;
use futures::channel::mpsc::{UnboundedReceiver, unbounded};

// A computer has none of what a phone has here.
pub struct Phone(());

impl Phone {
    // Whether the small window is another one than the app's own, and has to get each picture of the video.
    pub const SMALL_WINDOW_IS_APART: bool = false;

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

    pub fn wants_picture(&self) -> bool {
        false
    }

    pub fn show_picture(&self, _: &Texture) {}

    pub fn shrink(&self) -> Result<()> {
        Ok(())
    }
}
