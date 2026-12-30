use anyhow::{Context, Result};
use gpui::Window;
use objc2::{AnyThread, MainThreadMarker};
use objc2_app_kit::{NSApplication, NSImage};
use objc2_foundation::NSData;

use crate::ProgramIcon;

// Windows have no icon of their own here, but the app has one in the Dock, for as long as it runs.
pub fn set_window_icon(_: &Window, icon: ProgramIcon) -> Result<()> {
    let thread = MainThreadMarker::new().context("only the main thread can change the icon")?;
    let image = NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(icon.picture)).context("no picture")?;
    // SAFETY: the image is complete, and the app keeps it itself.
    unsafe { NSApplication::sharedApplication(thread).setApplicationIconImage(Some(&image)) };
    Ok(())
}
