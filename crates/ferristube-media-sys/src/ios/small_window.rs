use std::cell::RefCell;
use std::mem::forget;
use std::ptr::{NonNull, null, null_mut};
use std::sync::atomic::{AtomicU8, Ordering::Relaxed};

use anyhow::{Context, Result, ensure};
use block2::{DynBlock, RcBlock};
use ferristube_ios_sys::{on_main, root_controller};
use futures::channel::mpsc::UnboundedSender;
use objc2::rc::Retained;
use objc2::runtime::{Bool, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{AnyThread, MainThreadMarker, MainThreadOnly, available, define_class, msg_send};
use objc2_av_foundation::{
    AVQueuedSampleBufferRendering, AVQueuedSampleBufferRenderingStatus, AVSampleBufferDisplayLayer,
    AVSampleBufferVideoRenderer,
};
use objc2_av_kit::{
    AVPictureInPictureController, AVPictureInPictureControllerContentSource, AVPictureInPictureControllerDelegate,
    AVPictureInPictureSampleBufferPlaybackDelegate,
};
use objc2_core_foundation::{
    CFArray, CFMutableDictionary, CFRetained, CFString, CFType, CGPoint, CGRect, CGSize, kCFBooleanTrue,
};
use objc2_core_media::{
    CMClock, CMSampleBuffer, CMSampleTimingInfo, CMTime, CMTimeRange, CMTimebase, CMVideoDimensions,
    CMVideoFormatDescription, CMVideoFormatDescriptionCreateForImageBuffer, CMVideoFormatDescriptionMatchesImageBuffer,
    kCMSampleAttachmentKey_DisplayImmediately, kCMTimeInvalid, kCMTimeNegativeInfinity, kCMTimePositiveInfinity,
    kCMTimeZero,
};
use objc2_core_video::CVPixelBuffer;
use objc2_foundation::{NSError, NSNotification, NSNotificationCenter, NSString};
use objc2_ui_kit::{UIApplicationDidBecomeActiveNotification, UIApplicationWillResignActiveNotification, UIView};
use parking_lot::Mutex;

use super::tell;
use crate::Press;
use crate::apple::Shown;

// Fine enough for every frame rate.
const PARTS_OF_A_SECOND: i32 = 90_000;

// Which pictures of the video are wanted here. While the app is on screen, it draws them itself, and iOS only has to
// know what the small window would begin with.
static WANTED: AtomicU8 = AtomicU8::new(NONE);
const NONE: u8 = 0;
const ONE: u8 = 1;
const ALL: u8 = 2;

static SCREEN: Mutex<Option<Screen>> = Mutex::new(None);
static NOW: Mutex<Now> =
    Mutex::new(Now { is_playing: false, can_seek: false, position: 0.0, speed: 1.0, length: None });
static SIZES: Mutex<Option<UnboundedSender<bool>>> = Mutex::new(None);

thread_local! {
    // Only on the main thread.
    static WINDOW: RefCell<Option<Small>> = const { RefCell::new(None) };
}

#[derive(Clone, Copy)]
struct Now {
    is_playing: bool,
    can_seek: bool,
    // In seconds.
    position: f64,
    speed: f64,
    length: Option<f64>,
}

struct Small {
    controller: Retained<AVPictureInPictureController>,
    view: Retained<UIView>,
    layer: Retained<AVSampleBufferDisplayLayer>,
    // The controller only holds it weakly.
    _delegate: Retained<Delegate>,
}

// What takes the pictures.
enum Renderer {
    OfLayer(Retained<AVSampleBufferVideoRenderer>),
    // Before iOS 17, the layer did it itself.
    Layer(Retained<AVSampleBufferDisplayLayer>),
}

impl Renderer {
    fn new(layer: &Retained<AVSampleBufferDisplayLayer>) -> Self {
        if available!(ios = 17.0) {
            // SAFETY: it has no conditions.
            Self::OfLayer(unsafe { layer.sampleBufferRenderer() })
        } else {
            Self::Layer(layer.clone())
        }
    }

    fn queue(&self) -> &ProtocolObject<dyn AVQueuedSampleBufferRendering> {
        match self {
            Self::OfLayer(renderer) => ProtocolObject::from_ref(&**renderer),
            Self::Layer(layer) => ProtocolObject::from_ref(&**layer),
        }
    }

    // iOS takes the decoder away from apps in the background now and then.
    fn is_stuck(&self) -> bool {
        // SAFETY: none of them has any conditions.
        let (status, needs_flush) = unsafe {
            match self {
                Self::OfLayer(renderer) => (renderer.status(), renderer.requiresFlushToResumeDecoding()),
                #[expect(deprecated, reason = "what replaces them needs iOS 17")]
                Self::Layer(layer) => (layer.status(), layer.requiresFlushToResumeDecoding()),
            }
        };
        needs_flush || status == AVQueuedSampleBufferRenderingStatus::Failed
    }

    fn show(&self, sample: &CMSampleBuffer) {
        let is_stuck = self.is_stuck();
        // SAFETY: neither has any conditions.
        unsafe {
            if is_stuck {
                self.queue().flush();
            }
            self.queue().enqueueSampleBuffer(sample);
        }
    }
}

struct Screen {
    renderer: Renderer,
    clock: CFRetained<CMTimebase>,
    format: Option<CFRetained<CMVideoFormatDescription>>,
}

// SAFETY: the framework takes pictures on any thread, as long as they come one after the other, which the lock around
// it sees to. The other two are safe on every thread.
unsafe impl Send for Screen {}

// Whether `show_picture` would do anything. Costs nothing, so it can be asked for every picture.
pub fn wants_pictures() -> bool {
    WANTED.load(Relaxed) != NONE
}

// The picture that is due now, from any thread. iOS allows no drawing while nobody sees the app, so this must not wait
// for the app's own window.
pub fn show_picture(picture: &CVPixelBuffer) {
    if !wants_pictures() {
        return;
    }
    if let Some(screen) = &mut *SCREEN.lock() {
        let _ = WANTED.compare_exchange(ONE, NONE, Relaxed, Relaxed);
        if let Err(error) = screen.show(picture) {
            log::warn!("the small window misses a picture: {error:#}");
        }
    }
}

impl Screen {
    fn new(layer: &Retained<AVSampleBufferDisplayLayer>) -> Result<Self> {
        let mut clock = null_mut();
        // SAFETY: the place for the answer is valid, and a success leaves an object there that belongs to the caller.
        #[expect(deprecated, reason = "the crate lacks the one that replaces it")]
        let clock = unsafe {
            let status =
                CMTimebase::create_with_master_clock(None, &CMClock::host_time_clock(), NonNull::from(&mut clock));
            ensure!(status == 0, "a clock for the small window ({status})");
            CFRetained::from_raw(NonNull::new(clock).context("there is no clock")?)
        };
        // SAFETY: it has no conditions.
        unsafe { layer.setControlTimebase(Some(&clock)) };
        Ok(Self { renderer: Renderer::new(layer), clock, format: None })
    }

    fn follow(&self, now: &Now) {
        // SAFETY: none of them has any conditions.
        unsafe {
            self.clock.set_time(seconds(now.position));
            self.clock.set_rate(if now.is_playing { now.speed } else { 0.0 });
        }
    }

    fn show(&mut self, picture: &CVPixelBuffer) -> Result<()> {
        // SAFETY: both are valid.
        let fits = |format: &CFRetained<CMVideoFormatDescription>| unsafe {
            CMVideoFormatDescriptionMatchesImageBuffer(format, picture)
        };
        let format = match self.format.take().filter(fits) {
            Some(format) => format,
            None => describe(picture)?,
        };
        let format = self.format.insert(format);
        let mut sample = null_mut();
        // SAFETY: the places for the time and the answer are valid, and a success leaves an object there that belongs to
        // the caller.
        let sample = unsafe {
            let mut timing = CMSampleTimingInfo {
                duration: kCMTimeInvalid,
                presentationTimeStamp: self.clock.time(),
                decodeTimeStamp: kCMTimeInvalid,
            };
            let status = CMSampleBuffer::create_ready_with_image_buffer(
                None,
                picture,
                format,
                NonNull::from(&mut timing),
                NonNull::from(&mut sample),
            );
            ensure!(status == 0, "wrapping it ({status})");
            CFRetained::from_raw(NonNull::new(sample).context("there is none")?)
        };
        show_at_once(&sample)?;
        self.renderer.show(&sample);
        Ok(())
    }
}

fn describe(picture: &CVPixelBuffer) -> Result<CFRetained<CMVideoFormatDescription>> {
    let mut format = null();
    // SAFETY: the place for the answer is valid, and a success leaves an object there that belongs to the caller.
    unsafe {
        let status = CMVideoFormatDescriptionCreateForImageBuffer(None, picture, NonNull::from(&mut format));
        ensure!(status == 0, "describing it ({status})");
        Ok(CFRetained::from_raw(NonNull::new(format.cast_mut()).context("it has no description")?))
    }
}

// Each picture comes when it's due.
fn show_at_once(sample: &CMSampleBuffer) -> Result<()> {
    // SAFETY: the system documents a list of dictionaries that can be changed, with text as their keys.
    unsafe {
        let notes = sample.sample_attachments_array(true).context("it takes no notes")?;
        let notes = CFRetained::cast_unchecked::<CFArray<CFMutableDictionary<CFString, CFType>>>(notes);
        let note = notes.get(0).context("it takes no notes")?;
        note.set(kCMSampleAttachmentKey_DisplayImmediately, kCFBooleanTrue.context("the system has no word for yes")?);
    }
    Ok(())
}

fn seconds(time: f64) -> CMTime {
    // SAFETY: it has no conditions.
    unsafe { CMTime::with_seconds(time, PARTS_OF_A_SECOND) }
}

define_class!(
    // SAFETY: `NSObject` has no rules for its subclasses, and this one has no `Drop`.
    #[unsafe(super(NSObject))]
    struct Delegate;

    // SAFETY: it has no conditions.
    unsafe impl NSObjectProtocol for Delegate {}

    // SAFETY: the methods have the types of the protocol.
    unsafe impl AVPictureInPictureControllerDelegate for Delegate {
        #[unsafe(method(pictureInPictureControllerWillStartPictureInPicture:))]
        fn will_start(&self, _: &AVPictureInPictureController) {
            WANTED.store(ALL, Relaxed);
            tell_size(true);
        }

        #[unsafe(method(pictureInPictureController:failedToStartPictureInPictureWithError:))]
        fn has_failed(&self, _: &AVPictureInPictureController, error: &NSError) {
            log::warn!("there is no small window: {}", error.localizedDescription());
            WANTED.store(NONE, Relaxed);
            tell_size(false);
        }

        #[unsafe(method(pictureInPictureControllerDidStopPictureInPicture:))]
        fn did_stop(&self, _: &AVPictureInPictureController) {
            WANTED.store(NONE, Relaxed);
            tell_size(false);
        }

        // The app shows the video where it was, so there is nothing to get ready.
        #[unsafe(method(pictureInPictureController:restoreUserInterfaceForPictureInPictureStopWithCompletionHandler:))]
        fn restore(&self, _: &AVPictureInPictureController, done: &DynBlock<dyn Fn(Bool)>) {
            done.call((Bool::YES,));
        }
    }

    // SAFETY: the methods have the types of the protocol.
    unsafe impl AVPictureInPictureSampleBufferPlaybackDelegate for Delegate {
        #[unsafe(method(pictureInPictureController:setPlaying:))]
        fn set_playing(&self, _: &AVPictureInPictureController, is_playing: bool) {
            tell(if is_playing { Press::Play } else { Press::Pause });
        }

        #[unsafe(method(pictureInPictureControllerTimeRangeForPlayback:))]
        fn range(&self, _: &AVPictureInPictureController) -> CMTimeRange {
            // SAFETY: they are constants of the framework.
            unsafe {
                match NOW.lock().length {
                    Some(length) => CMTimeRange { start: kCMTimeZero, duration: seconds(length) },
                    // That's how iOS wants to hear of a live stream.
                    None => CMTimeRange { start: kCMTimeNegativeInfinity, duration: kCMTimePositiveInfinity },
                }
            }
        }

        #[unsafe(method(pictureInPictureControllerIsPlaybackPaused:))]
        fn is_paused(&self, _: &AVPictureInPictureController) -> bool {
            !NOW.lock().is_playing
        }

        #[unsafe(method(pictureInPictureController:didTransitionToRenderSize:))]
        fn did_resize(&self, _: &AVPictureInPictureController, _: CMVideoDimensions) {}

        #[unsafe(method(pictureInPictureController:skipByInterval:completionHandler:))]
        fn skip(&self, _: &AVPictureInPictureController, by: CMTime, done: &DynBlock<dyn Fn()>) {
            // SAFETY: it has no conditions.
            tell(Press::SeekBy(unsafe { by.seconds() }));
            done.call(());
        }
    }
);

fn tell_size(is_small: bool) {
    if let Some(sizes) = &*SIZES.lock() {
        let _ = sizes.unbounded_send(is_small);
    }
}

impl Small {
    fn new(main: MainThreadMarker) -> Result<Self> {
        // SAFETY: `init` is the initializer of `NSObject`.
        let delegate: Retained<Delegate> = unsafe { msg_send![super(Delegate::alloc().set_ivars(())), init] };
        let view = UIView::initWithFrame(UIView::alloc(main), CGRect::ZERO);
        // SAFETY: none of them has any conditions on the main thread. The controller holds what it needs.
        let (layer, controller) = unsafe {
            let layer = AVSampleBufferDisplayLayer::new();
            let source = AVPictureInPictureControllerContentSource::initWithSampleBufferDisplayLayer_playbackDelegate(
                AVPictureInPictureControllerContentSource::alloc(),
                &layer,
                ProtocolObject::from_ref(&*delegate),
            );
            let controller =
                AVPictureInPictureController::initWithContentSource(AVPictureInPictureController::alloc(), &source);
            controller.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
            (layer, controller)
        };
        view.setUserInteractionEnabled(false);
        view.layer().addSublayer(&layer);
        let screen = Screen::new(&layer)?;
        screen.follow(&NOW.lock());
        *SCREEN.lock() = Some(screen);
        Ok(Self { controller, view, layer, _delegate: delegate })
    }

    // Behind what the app draws, where the video usually is: iOS only shrinks what's in the window, and lets it grow out
    // of that place and back.
    fn place(&self, (width, height): (u32, u32), main: MainThreadMarker) {
        let content = root_controller(main).and_then(|controller| controller.view());
        let Some((content, window)) = content.and_then(|content| Some((content.clone(), content.window()?))) else {
            return;
        };
        let room = content.bounds().size;
        let shape = f64::from(height) / f64::from(width.max(1));
        let wide = room.width.min(room.height / shape.max(f64::MIN_POSITIVE));
        let size = CGSize::new(wide, wide * shape);
        let top = content.safeAreaInsets().top.min(room.height - size.height);
        self.view.setFrame(CGRect::new(CGPoint::new((room.width - wide) / 2.0, top), size));
        self.layer.setFrame(CGRect::new(CGPoint::ZERO, size));
        window.insertSubview_atIndex(&self.view, 0);
    }

    fn is_open(&self) -> bool {
        // SAFETY: it has no conditions.
        unsafe { self.controller.isPictureInPictureActive() }
    }
}

pub fn listen(sizes: UnboundedSender<bool>) {
    *SIZES.lock() = Some(sizes);
    on_main(|_| {
        // SAFETY: they are constants of the framework.
        let (leaves, is_back) =
            unsafe { (UIApplicationWillResignActiveNotification, UIApplicationDidBecomeActiveNotification) };
        // The small window opens before the app is gone, and needs pictures by then.
        hear(leaves, || {
            // SAFETY: it has no conditions.
            let opens = |small: &Small| unsafe { small.controller.canStartPictureInPictureAutomaticallyFromInline() };
            if WINDOW.with_borrow(|window| window.as_ref().is_some_and(opens)) {
                WANTED.store(ALL, Relaxed);
            }
        });
        hear(is_back, || {
            if !WINDOW.with_borrow(|window| window.as_ref().is_some_and(Small::is_open)) {
                WANTED.store(NONE, Relaxed);
            }
        });
    });
}

fn hear(name: &'static NSString, react: fn()) {
    let block = RcBlock::new(move |_: NonNull<NSNotification>| react());
    // SAFETY: the name is a constant of the framework. iOS sends both on the main thread, where all of this is.
    let observer = unsafe {
        NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(Some(name), None, None, &block)
    };
    // It ends with the app.
    forget(observer);
}

// Without a video, one that is open stays. The person may have paused it there.
pub fn want(video: Option<(u32, u32)>) {
    on_main(move |main| {
        WINDOW.with_borrow_mut(|window| {
            if window.is_none() && video.is_some() {
                match Small::new(main) {
                    Ok(small) => *window = Some(small),
                    Err(error) => log::warn!("there is no small window: {error:#}"),
                }
            }
            let Some(small) = window else { return };
            // SAFETY: it has no conditions.
            unsafe { small.controller.setCanStartPictureInPictureAutomaticallyFromInline(video.is_some()) };
            if small.is_open() {
                return;
            }
            WANTED.store(if video.is_some() { ONE } else { NONE }, Relaxed);
            if let Some(video) = video {
                small.place(video, main);
            }
        });
    });
}

pub fn open() {
    on_main(|_| {
        // The controller calls back at once.
        let controller = WINDOW.with_borrow(|window| window.as_ref().map(|small| small.controller.clone()));
        let Some(controller) = controller else { return };
        // SAFETY: neither has any conditions.
        unsafe {
            if controller.isPictureInPicturePossible() {
                WANTED.store(ALL, Relaxed);
                controller.startPictureInPicture();
            } else {
                log::warn!("iOS doesn't allow a small window right now");
            }
        }
    });
}

pub fn follow(shown: Option<&Shown>) {
    let now = match shown {
        Some(shown) => Now {
            is_playing: shown.media.is_playing,
            can_seek: shown.media.buttons.can_seek,
            position: shown.position(),
            speed: shown.media.speed,
            length: shown.media.length.map(|length| length.as_secs_f64()),
        },
        None => Now { is_playing: false, can_seek: false, position: 0.0, speed: 1.0, length: None },
    };
    *NOW.lock() = now;
    let is_there = SCREEN.lock().as_ref().map(|screen| screen.follow(&now)).is_some();
    if is_there {
        let is_over = shown.is_none();
        on_main(move |_| {
            let controller = WINDOW.with_borrow(|window| window.as_ref().map(|small| small.controller.clone()));
            let Some(controller) = controller else { return };
            // SAFETY: none of them has any conditions.
            unsafe {
                controller.setRequiresLinearPlayback(!now.can_seek);
                controller.invalidatePlaybackState();
                if is_over && controller.isPictureInPictureActive() {
                    controller.stopPictureInPicture();
                }
            }
        });
    }
}
