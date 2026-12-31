use anyhow::Result;
use ferristube_video_sys::Texture;
use futures::channel::mpsc::{UnboundedReceiver, unbounded};
use objc2_av_kit::AVPictureInPictureController;

use super::{small_window, sound};

// What only a phone has beside the media controls: sound while nobody sees the app, and a small window above the other
// apps.
pub struct Phone(());

impl Phone {
    // Whether the small window is another one than the app's own, and has to get each picture of the video.
    pub const SMALL_WINDOW_IS_APART: bool = true;

    // Tells whether the video has moved to a small window, for each time that changes.
    pub fn open() -> (Self, UnboundedReceiver<bool>) {
        if let Err(error) = sound::prepare() {
            log::warn!("videos may stay silent: {error:#}");
        }
        let (sizes, receiver) = unbounded();
        small_window::listen(sizes);
        (Self(()), receiver)
    }

    // iOS lets the sound of any app go on that says so in its `Info.plist`, for as long as it plays.
    pub fn set_in_background(&self, _: bool) -> Result<()> {
        Ok(())
    }

    pub fn has_small_window(&self) -> bool {
        // SAFETY: it has no conditions.
        unsafe { AVPictureInPictureController::isPictureInPictureSupported() }
    }

    // The width and height of the video, if it should go on in a small window when the person leaves the app.
    pub fn set_small_window(&self, video: Option<(u32, u32)>) -> Result<()> {
        small_window::want(video);
        Ok(())
    }

    // Costs nothing, so it can be asked for every picture.
    pub fn wants_picture(&self) -> bool {
        small_window::wants_pictures()
    }

    // The one that is due now.
    pub fn show_picture(&self, texture: &Texture) {
        small_window::show_picture(&texture.buffer());
    }

    // Right now, without leaving the app first.
    pub fn shrink(&self) -> Result<()> {
        small_window::open();
        Ok(())
    }
}

impl Drop for Phone {
    fn drop(&mut self) {
        small_window::want(None);
    }
}
