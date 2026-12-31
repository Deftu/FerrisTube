// Written for FerrisTube. See PATCHES.md.
use super::application::{current_platform, later};
use gpui_platform_apple::main_thread_marker;
use objc2::{AnyThread, MainThreadOnly, available, msg_send};
use objc2_foundation::{NSNumber, NSString};
use objc2_ui_kit::{
    UIDevice, UIDeviceOrientation, UIInterfaceOrientationMask, UIUserInterfaceIdiom,
    UIViewController, UIWindowSceneGeometryPreferencesIOS,
};
use std::cell::Cell;

/// One of the ways to hold a phone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    /// Either of its long sides is at the bottom.
    Sideways,
    /// Its short side is at the bottom.
    Upright,
}

thread_local! {
    static HELD: Cell<Option<Way>> = const { Cell::new(None) };
}

/// Turns the app, whatever way the phone is held. It lasts until the person holds the phone that way, and then the app
/// follows the phone again. With nothing, it follows right away. For the main thread.
pub fn hold_orientation(way: Option<Way>) {
    if HELD.replace(way) != way {
        // UIKit lays the window out while it turns, which comes back into the app. The app is busy with this call.
        later(|_| apply());
    }
}

fn apply() {
    let (Some(platform), Some(main_thread)) = (current_platform(), main_thread_marker()) else {
        return;
    };
    let device = UIDevice::currentDevice(main_thread);
    if !available!(ios = 16.0) {
        return apply_before_ios_16(&device);
    }
    platform
        .application
        .with_windows(|window| window.orientations_changed());
    let Some(scene) = platform.application.window_scene() else {
        return;
    };
    let preferences = UIWindowSceneGeometryPreferencesIOS::initWithInterfaceOrientations(
        UIWindowSceneGeometryPreferencesIOS::alloc(),
        match HELD.get() {
            Some(way) => mask(way),
            None => held_now(&device).map_or(everything(), mask),
        },
    );
    // Without a handler, a refusal has no effect. It happens when the app has just left the screen.
    scene.requestGeometryUpdateWithPreferences_errorHandler(&preferences, None);
}

/// There, an app can only say that the phone itself was turned. That lasts until it really is.
fn apply_before_ios_16(device: &UIDevice) {
    let turned = match HELD.get() {
        Some(Way::Sideways) => Some(UIDeviceOrientation::LandscapeLeft),
        Some(Way::Upright) => Some(UIDeviceOrientation::Portrait),
        None => None,
    };
    if let Some(turned) = turned.filter(|_| held_now(device) != HELD.get()) {
        let turned = NSNumber::new_isize(turned.0);
        let name = NSString::from_str("orientation");
        // SAFETY: the device has a number under this name.
        let _: () = unsafe { msg_send![device, setValue: &*turned, forKey: &*name] };
    }
    #[allow(deprecated)] // What replaces it needs iOS 16.
    UIViewController::attemptRotationToDeviceOrientation(device.mtm());
}

/// The person has turned the phone. What UIKit was told isn't updated, as somebody who has locked the rotation would
/// lose the turned picture by that.
pub(super) fn device_turned() {
    let Some(main_thread) = main_thread_marker() else {
        return;
    };
    let now = held_now(&UIDevice::currentDevice(main_thread));
    if now.is_some() && now == HELD.get() {
        HELD.set(None);
    }
}

/// Which ways round the app may show right now.
pub(super) fn allowed() -> UIInterfaceOrientationMask {
    HELD.get().map_or_else(everything, mask)
}

fn mask(way: Way) -> UIInterfaceOrientationMask {
    match way {
        Way::Sideways => UIInterfaceOrientationMask::Landscape,
        Way::Upright => UIInterfaceOrientationMask::Portrait,
    }
}

fn everything() -> UIInterfaceOrientationMask {
    let is_tablet = main_thread_marker().is_some_and(|main_thread| {
        UIDevice::currentDevice(main_thread).userInterfaceIdiom() == UIUserInterfaceIdiom::Pad
    });
    if is_tablet {
        UIInterfaceOrientationMask::All
    } else {
        UIInterfaceOrientationMask::AllButUpsideDown
    }
}

/// Nothing while it lies flat on a table.
fn held_now(device: &UIDevice) -> Option<Way> {
    match device.orientation() {
        UIDeviceOrientation::Portrait => Some(Way::Upright),
        UIDeviceOrientation::LandscapeLeft | UIDeviceOrientation::LandscapeRight => {
            Some(Way::Sideways)
        }
        _ => None,
    }
}
