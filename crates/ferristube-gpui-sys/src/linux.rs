mod awake;
mod battery;
mod date;
mod effects;
mod floating;
mod glow;
mod moving;
mod on_top;
mod picture;
mod taskbar;
mod titlebar;
mod window_place;
mod x11;

pub use awake::request_present;
pub use battery::is_on_battery;
pub use date::write_date;
pub use effects::are_animations_on;
pub use floating::{FloatingPlace, float_window, set_floating_ratio};
pub use glow::paint_glow;
pub use moving::{MovesWindow, double_click};
pub use on_top::{bring_to_front, can_stay_on_top, close_window, hide_window, is_window_hidden, keep_on_top};
pub use picture::picture;
pub use taskbar::{Taskbar, set_window_icon};
pub use titlebar::{buttons_left, buttons_right, small_window_buttons, titlebar, window_buttons};
pub use window_place::{Showing, WindowPlace, screen_room, set_smallest_size, show_window};

use crate::System;
// What both systems do in the same way, or not at all yet.
pub use crate::elsewhere::{
    BatteryWatch, Curtain, LastFrame, OldShape, change_shape, display_on_screen, has_own_shape, narrow_window,
    paint_filtered_video, paint_video, place_on_screen, reshape_window, set_shortcut_icons, shows_hdr, standing,
    watch_display, widen_window,
};

pub const SYSTEM: System = System {
    is_windows: false,
    has_command_key: false,
    has_menu_bar: false,
    has_glow: true,
    has_hdr: false,
    has_spheres: true,
    animates_full_screen: false,
    reshapes_windows: false,
    // They come from the app's desktop file.
    changes_icons: false,
    sees_through: true,
};
