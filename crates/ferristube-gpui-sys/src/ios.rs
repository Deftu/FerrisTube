#[path = "macos/date.rs"]
mod date;
mod display;
// Both of Apple's systems have the same renderer.
#[path = "macos/glow.rs"]
mod glow;
mod phone;
#[path = "macos/picture.rs"]
mod picture;
// The system has one window for the app here too.
#[path = "android/window.rs"]
mod window;

pub use date::write_date;
pub use display::{shows_hdr, watch_display};
pub use glow::paint_glow;
pub use phone::{are_animations_on, is_on_battery};
pub use picture::picture;
pub use window::{
    FloatingPlace, Showing, Taskbar, WindowPlace, bring_to_front, buttons_left, buttons_right, can_stay_on_top,
    close_window, double_click, float_window, hide_window, is_window_hidden, keep_on_top, screen_room,
    set_floating_ratio, set_smallest_size, set_window_icon, show_window, small_window_buttons, titlebar,
    window_buttons,
};

use crate::System;
pub use crate::elsewhere::{
    BatteryWatch, Curtain, LastFrame, MovesWindow, OldShape, change_shape, display_on_screen, has_own_shape,
    narrow_window, paint_filtered_video, paint_video, place_on_screen, request_present, reshape_window,
    set_shortcut_icons, standing, widen_window,
};

pub const SYSTEM: System = System {
    is_windows: false,
    has_command_key: false,
    has_menu_bar: false,
    has_glow: true,
    has_hdr: true,
    has_spheres: true,
    animates_full_screen: false,
    reshapes_windows: false,
    changes_icons: false,
    sees_through: false,
};
