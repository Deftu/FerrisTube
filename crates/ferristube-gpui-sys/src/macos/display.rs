use std::ptr::NonNull;

use block2::RcBlock;
use futures::StreamExt;
use futures::channel::mpsc::{UnboundedSender, unbounded};
use gpui::{App, DisplayLight, Window};
use gpui_platform_apple::{display_light, set_display_light};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObjectProtocol, ProtocolObject};
use objc2_app_kit::{
    NSApplicationDidChangeScreenParametersNotification, NSWindow, NSWindowDidChangeScreenNotification,
    NSWindowWillCloseNotification,
};
use objc2_foundation::{NSNotification, NSNotificationCenter, NSNotificationName};
use objc2_quartz_core::CAMetalLayer;

use super::handle::{handle, layer};

// The system doesn't say how bright a display is, only how many times brighter than white it can get. As in SDR, white
// is where ITU-R BT.2408 puts it in an HDR video. In nits.
const WHITE: f32 = 203.0;
// Below this, HDR would hardly look different.
const LEAST_HEADROOM: f64 = 1.1;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Change {
    Display,
    Closed,
}

struct Observers {
    center: Retained<NSNotificationCenter>,
    tokens: Vec<Retained<ProtocolObject<dyn NSObjectProtocol>>>,
}

impl Observers {
    fn listen(&mut self, name: &NSNotificationName, of: Option<&AnyObject>, sender: &UnboundedSender<Change>) {
        let (sender, is_close) = (sender.clone(), *name == *closes());
        let heard = RcBlock::new(move |_: NonNull<NSNotification>| {
            let _ = sender.unbounded_send(if is_close { Change::Closed } else { Change::Display });
        });
        // SAFETY: without a queue, the block runs on the thread that posts these, which is the main one. The center
        // copies it, and what it holds can be sent anywhere.
        let token = unsafe { self.center.addObserverForName_object_queue_usingBlock(Some(name), of, None, &heard) };
        self.tokens.push(token);
    }
}

impl Drop for Observers {
    fn drop(&mut self) {
        for token in &self.tokens {
            // SAFETY: the center gave this token.
            unsafe { self.center.removeObserver((**token).as_ref()) };
        }
    }
}

fn closes() -> &'static NSNotificationName {
    // SAFETY: a constant of AppKit.
    unsafe { NSWindowWillCloseNotification }
}

// Keeps up with what the window's display can show, and draws the window again when that changes. The system says so
// when the window goes to another display, and whenever the display has more or less brightness left for HDR.
pub fn watch_display(window: &Window, cx: &App) {
    let (Some(watched), Some(layer)) = (handle(window), layer(window)) else { return };
    let (sender, mut changes) = unbounded();
    let mut observers = Observers { center: NSNotificationCenter::defaultCenter(), tokens: Vec::with_capacity(3) };
    // SAFETY: constants of AppKit.
    let (moves, adjusts) =
        unsafe { (NSWindowDidChangeScreenNotification, NSApplicationDidChangeScreenParametersNotification) };
    let of: &AnyObject = watched.as_ref();
    observers.listen(moves, Some(of), &sender);
    observers.listen(closes(), Some(of), &sender);
    observers.listen(adjusts, None, &sender);
    follow(&watched, &layer);
    let window = window.window_handle();
    cx.spawn(async move |cx| {
        while changes.next().await == Some(Change::Display) {
            if follow(&watched, &layer) && window.update(cx, |_, window, _| window.refresh()).is_err() {
                break;
            }
        }
        drop(observers);
        set_display_light(&*layer, None);
    })
    .detach();
}

// Whether the window's display can show HDR. It only gets brighter once something in HDR is there.
pub fn shows_hdr(window: &Window) -> bool {
    layer(window).is_some_and(|layer| display_light(&*layer).is_some())
}

// Whether something is different now.
fn follow(window: &NSWindow, layer: &CAMetalLayer) -> bool {
    let light = light(window);
    if display_light(layer) == light {
        return false;
    }
    log::debug!("the window's display: {light:?}");
    set_display_light(layer, light);
    true
}

fn light(window: &NSWindow) -> Option<DisplayLight> {
    let screen = window.screen()?;
    if screen.maximumPotentialExtendedDynamicRangeColorComponentValue() < LEAST_HEADROOM {
        return None;
    }
    // What is possible right now. It grows within a second of the first HDR picture, and falls when white gets brighter.
    let headroom = screen.maximumExtendedDynamicRangeColorComponentValue().max(1.0) as f32;
    Some(DisplayLight { white: WHITE, peak: WHITE * headroom })
}
