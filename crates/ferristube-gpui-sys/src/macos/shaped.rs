use std::cell::Cell;
use std::ptr::from_ref;

use gpui::{App, Window};
use objc2::ffi::class_addMethod;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Imp, Sel};
use objc2::{msg_send, sel};
use objc2_app_kit::{NSEvent, NSWindow, NSWindowStyleMask};
use objc2_foundation::{NSPoint, NSRect, NSSize};

use super::handle::{handle, work_area};
use crate::sizing::{Follow, Parts, Sizes, widened};
use crate::{Shape, Side, Standing, Widths};

// A window that keeps its shape while people resize it, until `let_go`. Only the app's main window ever has one.
#[derive(Clone, Copy)]
struct Shaped {
    window: *const NSWindow,
    // As all lengths here, in the units of the desktop.
    shape: Shape,
    beside: Option<Beside>,
    held: Option<Held>,
    is_placed: bool,
    // What the window goes back to.
    smallest: NSSize,
}

// What it had when somebody took hold of an edge.
#[derive(Clone, Copy)]
struct Held {
    parts: Parts,
    size: NSSize,
}

#[derive(Clone, Copy)]
struct Beside {
    side: Side,
    widths: Widths,
    old_place: NSRect,
    place: NSRect,
}

thread_local! {
    static SHAPED: Cell<Option<Shaped>> = const { Cell::new(None) };
}

impl Shaped {
    fn of(window: &NSWindow) -> Option<Self> {
        SHAPED.get().filter(|shaped| shaped.window == from_ref(window))
    }

    fn sizes(&self) -> Sizes {
        Sizes::new(self.shape, self.beside.map(|beside| beside.widths))
    }

    fn keep(self, window: &NSWindow) {
        SHAPED.set(Some(self));
        let room = work_area(window).map_or((f64::MAX, f64::MAX), room);
        let (width, height) = self.sizes().smallest(room);
        window.setContentMinSize(NSSize { width, height });
    }
}

fn room(screen: NSRect) -> (f64, f64) {
    (screen.size.width, screen.size.height)
}

fn parts(window: &NSWindow, sizes: Sizes) -> Parts {
    let NSSize { width, height } = window.contentRectForFrameRect(window.frame()).size;
    sizes.parts(width, height)
}

pub(super) fn hold(window: &NSWindow, shape: Shape) -> Option<()> {
    hear_about_resizing(window)?;
    let smallest = Shaped::of(window).map_or_else(|| window.contentMinSize(), |shaped| shaped.smallest);
    let shaped = Shaped { window: from_ref(window), shape, beside: None, held: None, is_placed: false, smallest };
    shaped.keep(window);
    Some(())
}

pub(super) fn let_go(window: &NSWindow) {
    if let Some(shaped) = Shaped::of(window) {
        SHAPED.set(None);
        window.setContentMinSize(shaped.smallest);
    }
}

// Remembers a new lower limit for a window that has a shape of its own right now. Returns false for all others.
pub(super) fn put_off_smallest_size(window: &NSWindow, smallest: NSSize) -> bool {
    let shaped = Shaped::of(window);
    if let Some(shaped) = shaped {
        SHAPED.set(Some(Shaped { smallest, ..shaped }));
    }
    shaped.is_some()
}

// Once it has its first size.
pub(super) fn settle(window: &NSWindow) {
    if let Some(shaped) = Shaped::of(window) {
        SHAPED.set(Some(Shaped { is_placed: true, ..shaped }));
    }
}

// The size of a window with this height, all of it, within `area`.
pub(super) fn first_size(window: &NSWindow, height: f64, area: NSRect) -> Option<NSSize> {
    let sizes = Shaped::of(window)?.sizes();
    let nothing = Parts { picture: 0.0, beside: 0.0 };
    let (width, height) = sizes.size(sizes.resized(Follow::Height, (0.0, height), nothing, room(area)));
    Some(NSSize { width, height })
}

pub fn has_own_shape(window: &Window) -> bool {
    handle(window).is_some_and(|window| Shaped::of(&window).is_some())
}

pub fn standing(window: &Window) -> Standing {
    let Some(window) = handle(window) else { return Standing::Fixed };
    let Some(shaped) = Shaped::of(&window) else { return Standing::Fixed };
    if !shaped.is_placed || is_fixed(&window) {
        Standing::Fixed
    } else if window.inLiveResize() || NSEvent::pressedMouseButtons() != 0 {
        // While its title bar is dragged, the button is all there is to see.
        Standing::Held
    } else {
        Standing::Free
    }
}

fn is_fixed(window: &NSWindow) -> bool {
    window.isMiniaturized() || window.isZoomed() || window.styleMask().contains(NSWindowStyleMask::FullScreen)
}

// Makes the window wider for something beside its picture, and says on which side that is. Nothing if the screen has no
// room for it.
pub fn widen_window(window: &Window, widths: Widths, first: Side, cx: &App) -> Option<Side> {
    if standing(window) != Standing::Free {
        return None;
    }
    let widths = widths.scaled(window.ui_scale());
    let window = handle(window)?;
    let (shaped, screen, old_place) = (Shaped::of(&window)?, work_area(&window)?, window.frame());
    let left = old_place.origin.x;
    let (side, (left, right)) = widened(
        (left, left + old_place.size.width),
        (screen.origin.x, screen.origin.x + screen.size.width),
        widths,
        first,
    )?;
    let place = NSRect {
        origin: NSPoint { x: left, ..old_place.origin },
        size: NSSize { width: right - left, ..old_place.size },
    };
    Shaped { beside: Some(Beside { side, widths, old_place, place }), ..shaped }.keep(&window);
    move_later(window, place, cx);
    Some(side)
}

// The picture stays where it is, unless it had to make room before and nobody moved the window since.
pub fn narrow_window(window: &Window, cx: &App) {
    let Some(window) = handle(window) else { return };
    let Some((shaped, beside)) = Shaped::of(&window).and_then(|shaped| Some((shaped, shaped.beside?))) else { return };
    let mut place = window.frame();
    let wide = parts(&window, shaped.sizes()).beside;
    if place == beside.place {
        place = beside.old_place;
    } else {
        place.size.width -= wide;
        if beside.side == Side::Left {
            place.origin.x += wide;
        }
    }
    Shaped { beside: None, ..shaped }.keep(&window);
    move_later(window, place, cx);
}

// For when what is inside gets another scale. The window keeps its height.
pub fn change_shape(window: &Window, shape: Shape, cx: &App) {
    let ui_scale = window.ui_scale();
    let Some(window) = handle(window) else { return };
    let Some(shaped) = Shaped::of(&window) else { return };
    let shaped = Shaped { shape: shape.scaled(ui_scale), ..shaped };
    shaped.keep(&window);
    let Some(screen) = work_area(&window).filter(|_| !is_fixed(&window)) else { return };
    let size = window.contentRectForFrameRect(window.frame()).size;
    let size = constrained(shaped.sizes(), Follow::Height, size, parts(&window, shaped.sizes()), screen);
    move_later(window.clone(), resized_from_top(&window, size), cx);
}

fn constrained(sizes: Sizes, follow: Follow, size: NSSize, old: Parts, screen: NSRect) -> NSSize {
    let (width, height) = sizes.size(sizes.resized(follow, (size.width, size.height), old, room(screen)));
    NSSize { width, height }
}

// Places count from the lower left, but a window hangs from its upper edge.
fn resized_from_top(window: &NSWindow, size: NSSize) -> NSRect {
    let old = window.frame();
    let size = window.frameRectForContentRect(NSRect { origin: old.origin, size }).size;
    let y = old.origin.y + old.size.height - size.height;
    NSRect { origin: NSPoint { x: old.origin.x, y }, size }
}

// GPUI hears about the new size while it changes, which it can't handle while the window is borrowed.
fn move_later(window: Retained<NSWindow>, place: NSRect, cx: &App) {
    cx.foreground_executor().spawn(async move { window.setFrame_display(place, true) }).detach();
}

// GPUI's windows are their own delegates, and don't answer this question. The answer has to be there for the whole
// class, but it only changes something for the window with a shape.
fn hear_about_resizing(window: &NSWindow) -> Option<()> {
    let selector = sel!(windowWillResize:toSize:);
    let delegate = window.delegate()?;
    // The class that the window says it has: one that the system puts in between to observe it can go away again.
    // SAFETY: every object has `class`, which gives a class that is never freed.
    let class: &AnyClass = unsafe { msg_send![&*delegate, class] };
    if class.instance_method(selector).is_none() {
        // SAFETY: `will_resize` has the arguments and the result that the types name, which are the ones of
        // `windowWillResize:toSize:`. GPUI made the class, and only this thread uses it.
        let is_added = unsafe {
            let answer = std::mem::transmute::<
                unsafe extern "C-unwind" fn(&AnyObject, Sel, *mut NSWindow, NSSize) -> NSSize,
                Imp,
            >(will_resize);
            let types = c"{CGSize=dd}@:@{CGSize=dd}";
            class_addMethod(from_ref(class).cast_mut(), selector, answer, types.as_ptr())
        };
        if !is_added.as_bool() {
            log::error!("the window can't keep its shape");
            return None;
        }
        // The system looks up what a delegate answers when it's set.
        window.setDelegate(None);
        window.setDelegate(Some(&delegate));
    }
    Some(())
}

// SAFETY: only the system calls it, with the window that is about to change its size.
unsafe extern "C-unwind" fn will_resize(_: &AnyObject, _: Sel, window: *mut NSWindow, wanted: NSSize) -> NSSize {
    // SAFETY: the system passes a window that is alive during the call, or nothing.
    let Some(window) = (unsafe { window.as_ref() }) else { return wanted };
    let Some((shaped, screen)) = Shaped::of(window).zip(work_area(window)) else { return wanted };
    if window.styleMask().contains(NSWindowStyleMask::FullScreen) {
        return wanted;
    }
    let sizes = shaped.sizes();
    let now = window.frame();
    let is_held = window.inLiveResize();
    let old = shaped.held.filter(|_| is_held).unwrap_or_else(|| Held { parts: parts(window, sizes), size: now.size });
    SHAPED.set(Some(Shaped { held: is_held.then_some(old), ..shaped }));
    // It isn't told which edge somebody drags. The other side has the length from before or the one from now.
    let has_changed = |wanted: f64, now: f64, old: f64| (wanted - now).abs() >= 1.0 && (wanted - old).abs() >= 1.0;
    let is_wider = has_changed(wanted.width, now.size.width, old.size.width);
    let is_taller = has_changed(wanted.height, now.size.height, old.size.height);
    let follow = match (is_wider, is_taller) {
        (true, false) => Follow::Width,
        (false, true) => Follow::Height,
        _ => Follow::Both,
    };
    let inner = window.contentRectForFrameRect(NSRect { origin: now.origin, size: wanted }).size;
    let size = constrained(sizes, follow, inner, old.parts, screen);
    window.frameRectForContentRect(NSRect { origin: now.origin, size }).size
}
