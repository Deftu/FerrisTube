#[cfg(target_os = "android")]
mod android;
#[cfg(any(windows, target_os = "macos"))]
mod icon;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(any(windows, target_os = "macos"))]
mod tray;

#[cfg(target_os = "android")]
pub use android::Tray;
#[cfg(target_os = "linux")]
pub use linux::Tray;
#[cfg(any(windows, target_os = "macos"))]
pub use tray::Tray;

// Its number inside of the executable, which only Windows has, and the same as a PNG.
#[derive(Clone, Copy, Debug)]
pub struct TrayIcon {
    pub number: u16,
    pub picture: &'static [u8],
}

pub struct Labels<'a> {
    // Shows while the mouse is over the icon.
    pub name: &'a str,
    pub open: &'a str,
    pub quit: &'a str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    // Also a click on the icon.
    Open,
    Quit,
}
