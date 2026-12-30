use anyhow::{Context, Result};
use block2::RcBlock;
use gpui::Window;
use objc2::rc::Retained;
use objc2::runtime::Bool;
use objc2::{AnyThread, MainThreadMarker};
use objc2_app_kit::{NSApplication, NSBezierPath, NSColor, NSGradient, NSImage};
use objc2_foundation::{NSBundle, NSData, NSPoint, NSRect, NSSize};

use crate::ProgramIcon;

// The app's own icon. The others only exist while the app runs.
const OWN: u16 = 1;
// Apple's template for icons: the whole picture, the tile in the middle of it, and the tile's corners.
const SIDE: f64 = 1024.0;
const TILE: f64 = 824.0;
const RADIUS: f64 = 190.0;
// How much of the tile the logo takes, and the grays at the tile's top and bottom. All as macOS does it for the icon in
// the bundle.
const LOGO: f64 = 0.66;
const TOP: f64 = 0.16;
const BOTTOM: f64 = 0.06;

// Windows have no icon of their own here, but the app has one in the Dock, for as long as it runs.
pub fn set_window_icon(_: &Window, icon: ProgramIcon) -> Result<()> {
    let thread = MainThreadMarker::new().context("only the main thread can change the icon")?;
    // macOS puts the bundle's icon on a tile by itself, but none that comes from the app.
    let is_in_bundle = NSBundle::mainBundle().bundleIdentifier().is_some();
    let image = if icon.number == OWN && is_in_bundle { None } else { Some(on_tile(icon.picture)?) };
    // SAFETY: the image is complete, and the app keeps it itself. Without one it goes back to the bundle's.
    unsafe { NSApplication::sharedApplication(thread).setApplicationIconImage(image.as_deref()) };
    Ok(())
}

fn on_tile(picture: &[u8]) -> Result<Retained<NSImage>> {
    let logo = NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(picture)).context("no picture")?;
    let gray = |light| NSColor::colorWithSRGBRed_green_blue_alpha(light, light, light, 1.0);
    let shade = NSGradient::initWithStartingColor_endingColor(NSGradient::alloc(), &gray(TOP), &gray(BOTTOM));
    let shade = shade.context("no colors for the tile")?;
    let draw = RcBlock::new(move |_: NSRect| {
        let tile = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(centered(TILE), RADIUS, RADIUS);
        shade.drawInBezierPath_angle(&tile, -90.0);
        logo.drawInRect(centered(TILE * LOGO));
        Bool::YES
    });
    Ok(NSImage::imageWithSize_flipped_drawingHandler(NSSize::new(SIDE, SIDE), false, &draw))
}

fn centered(side: f64) -> NSRect {
    let start = (SIDE - side) / 2.0;
    NSRect::new(NSPoint::new(start, start), NSSize::new(side, side))
}
