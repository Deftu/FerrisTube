use std::cell::RefCell;
use std::path::PathBuf;
use std::ptr::NonNull;
use std::time::Instant;

use anyhow::Result;
use block2::RcBlock;
use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{AnyThread, Message};
use objc2_app_kit::NSImage;
use objc2_foundation::{NSArray, NSData, NSMutableDictionary, NSNumber, NSString};
use objc2_media_player::{
    MPChangePlaybackPositionCommandEvent, MPMediaItemArtwork, MPMediaItemPropertyArtist, MPMediaItemPropertyArtwork,
    MPMediaItemPropertyPlaybackDuration, MPMediaItemPropertyTitle, MPNowPlayingInfoCenter,
    MPNowPlayingInfoPropertyDefaultPlaybackRate, MPNowPlayingInfoPropertyElapsedPlaybackTime,
    MPNowPlayingInfoPropertyIsLiveStream, MPNowPlayingInfoPropertyPlaybackRate, MPNowPlayingPlaybackState,
    MPRemoteCommand, MPRemoteCommandCenter, MPRemoteCommandEvent, MPRemoteCommandHandlerStatus,
};
use raw_window_handle::HasWindowHandle;

use crate::{Media, Picture, Press};

const STEP: f64 = 10.0;

// What plays, in the Control Center. The system wants to hear of it on the main thread, where it doesn't wait for
// anything.
pub struct Controls {
    center: Retained<MPNowPlayingInfoCenter>,
    presses: UnboundedSender<Press>,
    // Nothing while the media keys belong to others.
    commands: RefCell<Option<Commands>>,
    shown: RefCell<Option<Shown>>,
    artwork: RefCell<Option<Retained<MPMediaItemArtwork>>>,
}

struct Shown {
    media: Media,
    at: Instant,
}

struct Commands {
    center: Retained<MPRemoteCommandCenter>,
    presses: UnboundedSender<Press>,
    targets: Vec<(Retained<MPRemoteCommand>, Retained<AnyObject>)>,
}

impl Controls {
    pub const IS_SUPPORTED: bool = true;

    pub fn start(_: Option<&dyn HasWindowHandle>, _: PathBuf) -> Result<(Self, UnboundedReceiver<Press>)> {
        let (presses, pressed) = unbounded();
        // SAFETY: it has no conditions.
        let center = unsafe { MPNowPlayingInfoCenter::defaultCenter() };
        let (commands, shown, artwork) = (RefCell::default(), RefCell::default(), RefCell::default());
        Ok((Self { center, presses, commands, shown, artwork }, pressed))
    }

    pub fn show(&self, media: Media) {
        let mut commands = self.commands.borrow_mut();
        commands.get_or_insert_with(|| Commands::listen(self.presses.clone())).offer(&media);
        let state =
            if media.is_playing { MPNowPlayingPlaybackState::Playing } else { MPNowPlayingPlaybackState::Paused };
        *self.shown.borrow_mut() = Some(Shown { media, at: Instant::now() });
        self.tell();
        // SAFETY: it has no conditions.
        unsafe { self.center.setPlaybackState(state) };
    }

    pub fn show_picture(&self, picture: Option<Picture>) {
        let artwork = picture.and_then(|picture| artwork(&picture));
        self.artwork.replace(artwork);
        self.tell();
    }

    pub fn clear(&self) {
        self.commands.replace(None);
        self.shown.replace(None);
        self.artwork.replace(None);
        // SAFETY: neither has any conditions.
        unsafe {
            self.center.setNowPlayingInfo(None);
            self.center.setPlaybackState(MPNowPlayingPlaybackState::Stopped);
        }
    }

    // The system only takes everything at once.
    fn tell(&self) {
        let shown = self.shown.borrow();
        let Some(Shown { media, at }) = &*shown else { return };
        let passed = if media.is_playing { at.elapsed().as_secs_f64() * media.speed } else { 0.0 };
        let position = media.position.as_secs_f64() + passed;
        let position = media.length.map_or(position, |length| position.min(length.as_secs_f64()));
        let rate = if media.is_playing { media.speed } else { 0.0 };
        let info = NSMutableDictionary::<NSString, AnyObject>::new();
        let set = |key: &NSString, value: &AnyObject| info.insert(key, value);
        // SAFETY: the keys are constants of the framework.
        unsafe {
            set(MPMediaItemPropertyTitle, &NSString::from_str(&media.title));
            if let Some(channel) = &media.channel {
                set(MPMediaItemPropertyArtist, &NSString::from_str(channel));
            }
            if let Some(length) = media.length {
                set(MPMediaItemPropertyPlaybackDuration, &NSNumber::new_f64(length.as_secs_f64()));
                set(MPNowPlayingInfoPropertyElapsedPlaybackTime, &NSNumber::new_f64(position));
            }
            set(MPNowPlayingInfoPropertyPlaybackRate, &NSNumber::new_f64(rate));
            set(MPNowPlayingInfoPropertyDefaultPlaybackRate, &NSNumber::new_f64(media.speed));
            set(MPNowPlayingInfoPropertyIsLiveStream, &NSNumber::new_bool(media.is_live));
            if let Some(artwork) = &*self.artwork.borrow() {
                set(MPMediaItemPropertyArtwork, artwork);
            }
        }
        // SAFETY: every value has the type that the system documents for its key.
        unsafe { self.center.setNowPlayingInfo(Some(&info)) };
    }
}

impl Drop for Controls {
    fn drop(&mut self) {
        self.clear();
    }
}

impl Commands {
    fn listen(presses: UnboundedSender<Press>) -> Self {
        // SAFETY: it has no conditions.
        let center = unsafe { MPRemoteCommandCenter::sharedCommandCenter() };
        let mut this = Self { center: center.clone(), presses, targets: Vec::new() };
        // SAFETY: none of them has any conditions.
        unsafe {
            this.hear(center.playCommand(), Press::Play);
            this.hear(center.pauseCommand(), Press::Pause);
            this.hear(center.togglePlayPauseCommand(), Press::Toggle);
            this.hear(center.stopCommand(), Press::Stop);
            this.hear(center.nextTrackCommand(), Press::Next);
            this.hear(center.previousTrackCommand(), Press::Previous);
            let (forward, backward) = (center.skipForwardCommand(), center.skipBackwardCommand());
            let step = NSArray::from_retained_slice(&[NSNumber::new_f64(STEP)]);
            forward.setPreferredIntervals(&step);
            backward.setPreferredIntervals(&step);
            this.hear(Retained::into_super(forward), Press::SeekBy(STEP));
            this.hear(Retained::into_super(backward), Press::SeekBy(-STEP));
            this.hear_with(Retained::into_super(center.changePlaybackPositionCommand()), |event| {
                let event = event.downcast_ref::<MPChangePlaybackPositionCommandEvent>()?;
                Some(Press::SeekTo(event.positionTime()))
            });
        }
        this
    }

    fn hear(&mut self, command: Retained<MPRemoteCommand>, press: Press) {
        self.hear_with(command, move |_| Some(press));
    }

    fn hear_with(
        &mut self,
        command: Retained<MPRemoteCommand>,
        read: impl Fn(&MPRemoteCommandEvent) -> Option<Press> + 'static,
    ) {
        let presses = self.presses.clone();
        let handler = RcBlock::new(move |event: NonNull<MPRemoteCommandEvent>| {
            // SAFETY: the system passes an event that lives until the call is over.
            match read(unsafe { event.as_ref() }) {
                Some(press) if presses.unbounded_send(press).is_ok() => MPRemoteCommandHandlerStatus::Success,
                _ => MPRemoteCommandHandlerStatus::CommandFailed,
            }
        });
        // SAFETY: the handler has the type that the system documents.
        let target = unsafe { command.addTargetWithHandler(&handler) };
        self.targets.push((command, target));
    }

    // The buttons that wind would take the place of those for the next and the previous video.
    fn offer(&self, media: &Media) {
        let (center, buttons) = (&self.center, media.buttons);
        let winds = buttons.can_seek && !buttons.has_next && !buttons.has_previous;
        // SAFETY: none of them has any conditions.
        unsafe {
            center.nextTrackCommand().setEnabled(buttons.has_next);
            center.previousTrackCommand().setEnabled(buttons.has_previous);
            center.skipForwardCommand().setEnabled(winds);
            center.skipBackwardCommand().setEnabled(winds);
            center.changePlaybackPositionCommand().setEnabled(buttons.can_seek && media.length.is_some());
        }
    }
}

impl Drop for Commands {
    fn drop(&mut self) {
        for (command, target) in &self.targets {
            // SAFETY: the target came from this command.
            unsafe { command.removeTarget(Some(target)) };
        }
    }
}

fn artwork(picture: &Picture) -> Option<Retained<MPMediaItemArtwork>> {
    let image = NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(picture.file()))?;
    let size = image.size();
    let image = RcBlock::new(move |_| NonNull::from(&*image.retain()));
    // SAFETY: the picture lives as long as the block that hands it out, which the artwork keeps.
    Some(unsafe { MPMediaItemArtwork::initWithBoundsSize_requestHandler(MPMediaItemArtwork::alloc(), size, &image) })
}
