use anyhow::Result;
use ferristube_android_sys::Argument::{Bool, Int};
use ferristube_android_sys::{Topic, call_static, call_static_bool, listen};
use ferristube_video_sys::Texture;
use futures::channel::mpsc::{UnboundedReceiver, unbounded};

const PLAYBACK: &str = "Playback";
const ACTIVITY: &str = "MainActivity";

// What only a phone has beside the media controls: sound while nobody sees the app, and a small window above the other
// apps. Both are off until they're asked for, and off again once this is dropped.
pub struct Phone(());

impl Phone {
    // Whether the small window is another one than the app's own, and has to get each picture of the video.
    pub const SMALL_WINDOW_IS_APART: bool = false;

    // Tells whether the window has become a small one, for each time that changes.
    pub fn open() -> (Self, UnboundedReceiver<bool>) {
        let (sizes, receiver) = unbounded();
        listen(Topic::PictureInPicture, move |event| {
            let _ = sizes.unbounded_send(event.number != 0);
        });
        (Self(()), receiver)
    }

    // Whether the sound goes on while nobody sees the app. Has to be asked for while the app is on screen.
    pub fn set_in_background(&self, is_wanted: bool) -> Result<()> {
        call_static(PLAYBACK, "setInBackground", &[Bool(is_wanted)])
    }

    pub fn has_small_window(&self) -> bool {
        call_static_bool(ACTIVITY, "hasPictureInPicture", &[]).unwrap_or(false)
    }

    // The width and height of the video, if the window should become small when the person leaves the app.
    pub fn set_small_window(&self, video: Option<(u32, u32)>) -> Result<()> {
        let (width, height) = video.unwrap_or_default();
        let side = |side: u32| Int(i32::try_from(side).unwrap_or(i32::MAX));
        call_static(ACTIVITY, "setPictureInPicture", &[side(width), side(height)])
    }

    pub fn wants_picture(&self) -> bool {
        false
    }

    pub fn show_picture(&self, _: &Texture) {}

    // Right now, without leaving the app first.
    pub fn shrink(&self) -> Result<()> {
        call_static(ACTIVITY, "enterPictureInPicture", &[])
    }
}

impl Drop for Phone {
    fn drop(&mut self) {
        if let Err(error) = self.set_small_window(None).and_then(|()| self.set_in_background(false)) {
            log::warn!("Android still shows the video outside of the app: {error:#}");
        }
    }
}
