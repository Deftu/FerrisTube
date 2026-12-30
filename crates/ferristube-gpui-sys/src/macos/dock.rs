use anyhow::Result;
use gpui::{App, Window};
use objc2::MainThreadMarker;
use objc2_app_kit::NSApplication;
use objc2_foundation::NSString;

use crate::Progress;

// Shows the progress as a badge on the app's icon in the Dock.
pub struct Taskbar;

impl Taskbar {
    pub fn of(_: &Window) -> Result<Self> {
        Ok(Self)
    }

    pub fn show(&self, progress: Progress, _: &App) {
        let Some(thread) = MainThreadMarker::new() else { return };
        let badge = match progress {
            Progress::None => None,
            Progress::Unknown => Some("…".to_owned()),
            Progress::Running(percent) | Progress::Paused(percent) => Some(format!("{percent}%")),
            Progress::Failed(_) => Some("!".to_owned()),
        };
        let badge = badge.map(|badge| NSString::from_str(&badge));
        NSApplication::sharedApplication(thread).dockTile().setBadgeLabel(badge.as_deref());
    }
}
