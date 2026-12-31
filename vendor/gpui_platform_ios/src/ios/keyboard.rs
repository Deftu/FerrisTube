// Written for FerrisTube. See PATCHES.md.
use block2::RcBlock;
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::{NSDictionary, NSNotification, NSNumber, NSValue};
use objc2_ui_kit::{
    NSValueUIGeometryExtensions, UIKeyboardAnimationCurveUserInfoKey,
    UIKeyboardAnimationDurationUserInfoKey, UIKeyboardFrameEndUserInfoKey, UIView,
    UIViewAnimationOptions,
};
use std::cell::Cell;
use std::time::{Duration, Instant};

/// The system's animation can end a little after the time that it says.
const REST: Duration = Duration::from_millis(80);

/// How much of the window the keyboard covers, also while it moves. The system only says where it goes and with which
/// curve, and nobody else knows that curve. So a view that nobody sees moves along with it, and says how far it is.
pub(super) struct Keyboard {
    probe: Retained<UIView>,
    target: Cell<f32>,
    until: Cell<Option<Instant>>,
}

/// Where the keyboard goes, and how.
pub(super) struct Move {
    pub(super) height: f32,
    duration: f64,
    curve: usize,
}

impl Move {
    /// `view` fills the window.
    pub(super) fn read(notification: &NSNotification, view: &UIView) -> Option<Self> {
        let info = notification.userInfo()?;
        // SAFETY: constants of UIKit.
        let (frame, duration, curve) = unsafe {
            (
                info.objectForKey(UIKeyboardFrameEndUserInfoKey)?,
                number(&info, UIKeyboardAnimationDurationUserInfoKey),
                number(&info, UIKeyboardAnimationCurveUserInfoKey),
            )
        };
        // SAFETY: UIKit puts a `CGRect` under this key.
        let frame = unsafe { frame.downcast_ref::<NSValue>()?.CGRectValue() };
        let frame = view.convertRect_fromView(frame, None);
        // A keyboard that isn't at the bottom edge floats above the page.
        let bottom = view.bounds().size.height;
        let is_docked = frame.origin.y + frame.size.height >= bottom - 1.;
        let height = if is_docked {
            (bottom - frame.origin.y).max(0.)
        } else {
            0.
        };
        Some(Self {
            height: height as f32,
            duration: duration.map_or(0., |number| number.doubleValue()),
            curve: curve.map_or(0, |number| number.unsignedIntegerValue()),
        })
    }

    pub(super) fn away() -> Self {
        Self {
            height: 0.,
            duration: 0.,
            curve: 0,
        }
    }
}

fn number(info: &NSDictionary, key: &objc2_foundation::NSString) -> Option<Retained<NSNumber>> {
    info.objectForKey(key)?.downcast::<NSNumber>().ok()
}

fn frame(height: f32) -> CGRect {
    CGRect::new(CGPoint::ZERO, CGSize::new(1., f64::from(height)))
}

impl Keyboard {
    pub(super) fn new(parent: &UIView, main_thread: MainThreadMarker) -> Self {
        let probe = UIView::initWithFrame(UIView::alloc(main_thread), frame(0.));
        probe.setAlpha(0.);
        probe.setUserInteractionEnabled(false);
        parent.addSubview(&probe);
        Self {
            probe,
            target: Cell::new(0.),
            until: Cell::new(None),
        }
    }

    /// Returns the height that it has at once, if it doesn't move there.
    pub(super) fn go(&self, to: &Move, main_thread: MainThreadMarker) -> Option<f32> {
        if self.target.replace(to.height) == to.height {
            return None;
        }
        if to.duration <= 0. {
            self.until.set(None);
            self.probe.layer().removeAllAnimations();
            self.probe.setFrame(frame(to.height));
            return Some(to.height);
        }
        let (probe, height) = (self.probe.clone(), to.height);
        let animations = RcBlock::new(move || probe.setFrame(frame(height)));
        // The curves of the system have numbers of their own, at the place where the options have theirs.
        let options =
            UIViewAnimationOptions(to.curve << 16) | UIViewAnimationOptions::BeginFromCurrentState;
        UIView::animateWithDuration_delay_options_animations_completion(
            to.duration,
            0.,
            options,
            &animations,
            None,
            main_thread,
        );
        self.until.set(Some(
            Instant::now() + Duration::from_secs_f64(to.duration) + REST,
        ));
        None
    }

    /// The height right now, while it moves.
    pub(super) fn follow(&self) -> Option<f32> {
        let until = self.until.get()?;
        let target = self.target.get();
        if Instant::now() >= until {
            self.until.set(None);
            return Some(target);
        }
        // SAFETY: what it returns is only read, and right here.
        let shown = unsafe { self.probe.layer().presentationLayer() };
        Some(shown.map_or(target, |layer| layer.bounds().size.height as f32))
    }

    pub(super) fn is_moving(&self) -> bool {
        self.until.get().is_some()
    }
}
