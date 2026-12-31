use std::mem::forget;
use std::ptr::NonNull;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Once, OnceLock};
use std::time::Duration;

use anyhow::{Context, Result, anyhow};
use block2::RcBlock;
use dispatch2::{DispatchQueue, DispatchRetained, DispatchTime};
use objc2_avf_audio::{
    AVAudioSession, AVAudioSessionCategoryOptions, AVAudioSessionCategoryPlayback,
    AVAudioSessionInterruptionNotification, AVAudioSessionInterruptionOptionKey, AVAudioSessionInterruptionOptions,
    AVAudioSessionInterruptionType, AVAudioSessionInterruptionTypeKey, AVAudioSessionModeMoviePlayback,
    AVAudioSessionRouteChangeNotification, AVAudioSessionRouteChangeReason, AVAudioSessionRouteChangeReasonKey,
    AVAudioSessionSetActiveOptions,
};
use objc2_foundation::{NSError, NSNotification, NSNotificationCenter, NSNumber, NSString};

use super::tell;
use crate::Press;

// The player keeps the sound device running for a moment after a video, and iOS refuses to let go of one that runs.
const LETS_GO: Duration = Duration::from_secs(5);

static IS_PLAYING: AtomicBool = AtomicBool::new(false);
// Whether a call or another app has stopped a video that was playing.
static WAS_PLAYING: AtomicBool = AtomicBool::new(false);

// iOS can take a while for these, so they stay away from the main thread, in order.
fn queue() -> &'static DispatchQueue {
    static QUEUE: OnceLock<DispatchRetained<DispatchQueue>> = OnceLock::new();
    QUEUE.get_or_init(|| DispatchQueue::new("dev.deftu.ferristube.sound", None))
}

// Goes before the first sound: iOS changes the sound device with it. Without it, the switch for silence would silence
// videos too, and they would stop once nobody sees the app. Other apps play on until there is a sound.
pub fn prepare() -> Result<()> {
    // SAFETY: none of them has any conditions, and the names are constants of the framework.
    unsafe {
        let category = AVAudioSessionCategoryPlayback.context("this iOS can't play videos")?;
        let mode = AVAudioSessionModeMoviePlayback.context("this iOS can't play videos")?;
        AVAudioSession::sharedInstance()
            .setCategory_mode_options_error(category, mode, AVAudioSessionCategoryOptions::empty())
            .map_err(|error| describe(&error))
    }
}

pub fn follow(is_playing: Option<bool>) {
    let was_playing = IS_PLAYING.swap(is_playing == Some(true), Relaxed);
    match is_playing {
        Some(true) if !was_playing => queue().exec_async(|| {
            // SAFETY: it has no conditions.
            if let Err(error) = unsafe { AVAudioSession::sharedInstance().setActive_error(true) } {
                log::warn!("another app keeps the sound: {:#}", describe(&error));
            }
        }),
        None => {
            WAS_PLAYING.store(false, Relaxed);
            if let Ok(when) = DispatchTime::try_from(LETS_GO) {
                let _ = queue().after(when, let_go);
            }
        }
        Some(_) => {}
    }
}

// What another app has played before goes on then.
fn let_go() {
    if IS_PLAYING.load(Relaxed) {
        return;
    }
    let options = AVAudioSessionSetActiveOptions::NotifyOthersOnDeactivation;
    // SAFETY: it has no conditions.
    if let Err(error) = unsafe { AVAudioSession::sharedInstance().setActive_withOptions_error(false, options) } {
        log::info!("other apps don't get the sound back yet: {:#}", describe(&error));
    }
}

pub fn listen() {
    static STARTED: Once = Once::new();
    STARTED.call_once(|| {
        // SAFETY: they are constants of the framework.
        let (interrupted, rerouted) =
            unsafe { (AVAudioSessionInterruptionNotification, AVAudioSessionRouteChangeNotification) };
        hear(interrupted, on_interruption);
        hear(rerouted, on_new_route);
    });
}

fn hear(name: Option<&'static NSString>, react: fn(&NSNotification)) {
    let block = RcBlock::new(move |notification: NonNull<NSNotification>| {
        // SAFETY: the system passes a notification that lives until the call is over.
        react(unsafe { notification.as_ref() });
    });
    // SAFETY: the name is a constant of the framework, and the block can run on any thread.
    let observer = unsafe {
        NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(name, None, None, &block)
    };
    // It ends with the app.
    forget(observer);
}

// A call, an alarm, or another app that plays something.
fn on_interruption(notification: &NSNotification) {
    // SAFETY: they are constants of the framework.
    let (kind, options) = unsafe { (AVAudioSessionInterruptionTypeKey, AVAudioSessionInterruptionOptionKey) };
    let Some(kind) = number(notification, kind) else { return };
    if AVAudioSessionInterruptionType(kind) == AVAudioSessionInterruptionType::Began {
        WAS_PLAYING.store(IS_PLAYING.load(Relaxed), Relaxed);
        return tell(Press::Pause);
    }
    let options = AVAudioSessionInterruptionOptions(number(notification, options).unwrap_or_default());
    if WAS_PLAYING.swap(false, Relaxed) && options.contains(AVAudioSessionInterruptionOptions::ShouldResume) {
        tell(Press::Play);
    }
}

fn on_new_route(notification: &NSNotification) {
    // SAFETY: it's a constant of the framework.
    let reason = number(notification, unsafe { AVAudioSessionRouteChangeReasonKey });
    // The headphones are gone, and nobody wants to hear the video out loud.
    if reason.map(AVAudioSessionRouteChangeReason) == Some(AVAudioSessionRouteChangeReason::OldDeviceUnavailable) {
        tell(Press::Pause);
    }
}

fn number(notification: &NSNotification, key: Option<&'static NSString>) -> Option<usize> {
    let value = notification.userInfo()?.objectForKey(key?)?;
    Some(value.downcast_ref::<NSNumber>()?.unsignedIntegerValue())
}

fn describe(error: &NSError) -> anyhow::Error {
    anyhow!("{}", error.localizedDescription())
}
