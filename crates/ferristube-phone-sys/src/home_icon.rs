#[cfg(not(any(target_os = "android", target_os = "ios")))]
use std::sync::atomic::{AtomicUsize, Ordering};

#[cfg(not(target_os = "ios"))]
use anyhow::Result;
#[cfg(target_os = "android")]
use ferristube_android_sys::Argument::Text;
#[cfg(target_os = "android")]
use ferristube_android_sys::{call_static, call_static_text};
#[cfg(not(target_os = "ios"))]
use futures::channel::oneshot::{Receiver, channel};

#[cfg(target_os = "ios")]
pub use crate::ios::{change_home_icon, changes_icon, home_icon};

// What the app looks like among the phone's others.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HomeIcon {
    #[default]
    FerrisTube,
    YouTube,
    ClassicTv,
}

impl HomeIcon {
    pub const ALL: [Self; 3] = [Self::FerrisTube, Self::YouTube, Self::ClassicTv];

    pub fn name(self) -> &'static str {
        match self {
            Self::FerrisTube => "FerrisTube",
            Self::YouTube => "YouTube",
            Self::ClassicTv => "Classic TV",
        }
    }

    // The name of its alias in the manifest. A phone keeps it over every update, so it can never change.
    #[cfg(target_os = "android")]
    fn alias(self) -> &'static str {
        match self {
            Self::FerrisTube => "FerrisTubeIcon",
            Self::YouTube => "YouTubeIcon",
            Self::ClassicTv => "ClassicTvIcon",
        }
    }
}

#[cfg(not(target_os = "ios"))]
pub fn changes_icon() -> bool {
    true
}

// The one that the system shows now. It asks the system each time.
#[cfg(target_os = "android")]
pub fn home_icon() -> HomeIcon {
    let alias = call_static_text("Icons", "current", &[]).unwrap_or_else(|error| {
        log::warn!("the app's icon: {error:#}");
        None
    });
    HomeIcon::ALL.into_iter().find(|icon| alias.as_deref() == Some(icon.alias())).unwrap_or_default()
}

// The answer comes once the system has done it, or refused.
#[cfg(target_os = "android")]
pub fn change_home_icon(icon: HomeIcon) -> Receiver<Result<()>> {
    let (sender, receiver) = channel();
    std::thread::spawn(move || {
        let _ = sender.send(call_static("Icons", "change", &[Text(icon.alias())]));
    });
    receiver
}

// Finishes a change that was cut off, so that there is always one icon.
#[cfg(target_os = "android")]
pub fn repair_home_icon() {
    std::thread::spawn(|| {
        if let Err(error) = call_static("Icons", "repair", &[]) {
            log::warn!("the app's icon: {error:#}");
        }
    });
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
static CHOSEN: AtomicUsize = AtomicUsize::new(0);

#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn home_icon() -> HomeIcon {
    HomeIcon::ALL[CHOSEN.load(Ordering::Relaxed)]
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn change_home_icon(icon: HomeIcon) -> Receiver<Result<()>> {
    CHOSEN.store(icon as usize, Ordering::Relaxed);
    let (sender, receiver) = channel();
    let _ = sender.send(Ok(()));
    receiver
}
