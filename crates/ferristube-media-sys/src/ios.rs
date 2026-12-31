mod phone;
mod small_window;
mod sound;

use std::ptr::NonNull;

use block2::RcBlock;
use futures::channel::mpsc::UnboundedSender;
use objc2::rc::Retained;
use objc2::{AnyThread, Message, msg_send};
use objc2_core_foundation::CGSize;
use objc2_foundation::NSData;
use objc2_media_player::MPMediaItemArtwork;
use objc2_ui_kit::UIImage;
use parking_lot::Mutex;

pub use self::phone::Phone;
use crate::apple::Shown;
use crate::{Picture, Press};

static PRESSES: Mutex<Option<UnboundedSender<Press>>> = Mutex::new(None);

fn tell(press: Press) {
    if let Some(presses) = &*PRESSES.lock() {
        let _ = presses.unbounded_send(press);
    }
}

pub fn listen(presses: &UnboundedSender<Press>) {
    *PRESSES.lock() = Some(presses.clone());
    sound::listen();
}

pub fn follow(shown: Option<&Shown>) {
    sound::follow(shown.map(|shown| shown.media.is_playing));
    small_window::follow(shown);
}

pub fn artwork(picture: &Picture) -> Option<Retained<MPMediaItemArtwork>> {
    let image = UIImage::imageWithData(&NSData::with_bytes(picture.file()))?;
    // SAFETY: nothing changes the picture meanwhile.
    let size = unsafe { image.size() };
    let image = RcBlock::new(move |_: CGSize| NonNull::from(&*image.retain()));
    // SAFETY: `objc2-media-player` only has this one for macOS, whose block gives another kind of picture. The picture
    // lives as long as the block that hands it out, which the artwork keeps.
    Some(unsafe { msg_send![MPMediaItemArtwork::alloc(), initWithBoundsSize: size, requestHandler: &*image] })
}
