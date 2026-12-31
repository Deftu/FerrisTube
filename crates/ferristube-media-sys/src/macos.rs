use std::ptr::NonNull;

use block2::RcBlock;
use futures::channel::mpsc::UnboundedSender;
use objc2::rc::Retained;
use objc2::{AnyThread, Message};
use objc2_app_kit::NSImage;
use objc2_foundation::NSData;
use objc2_media_player::{MPMediaItemArtwork, MPNowPlayingInfoCenter, MPNowPlayingPlaybackState};

use crate::apple::Shown;
use crate::{Picture, Press};

pub fn listen(_: &UnboundedSender<Press>) {}

pub fn follow(shown: Option<&Shown>) {
    let state = match shown {
        Some(shown) if shown.media.is_playing => MPNowPlayingPlaybackState::Playing,
        Some(_) => MPNowPlayingPlaybackState::Paused,
        None => MPNowPlayingPlaybackState::Stopped,
    };
    // SAFETY: neither has any conditions.
    unsafe { MPNowPlayingInfoCenter::defaultCenter().setPlaybackState(state) };
}

pub fn artwork(picture: &Picture) -> Option<Retained<MPMediaItemArtwork>> {
    let image = NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(picture.file()))?;
    let size = image.size();
    let image = RcBlock::new(move |_| NonNull::from(&*image.retain()));
    // SAFETY: the picture lives as long as the block that hands it out, which the artwork keeps.
    Some(unsafe { MPMediaItemArtwork::initWithBoundsSize_requestHandler(MPMediaItemArtwork::alloc(), size, &image) })
}
