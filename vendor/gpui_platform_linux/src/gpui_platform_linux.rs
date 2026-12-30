// Changed for FerrisTube. See PATCHES.md.
#![cfg(any(target_os = "linux", target_os = "freebsd"))]
mod linux;

pub use linux::{
    TitleClick, button_layout, close_window, current_platform, is_window_hidden, linux_platform,
    set_window_hidden, title_click,
};
