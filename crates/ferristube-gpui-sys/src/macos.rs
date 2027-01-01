mod app_icon;
mod battery;
mod date;
mod display;
mod dock;
mod effects;
mod end;
mod floating;
mod glow;
mod handle;
mod on_top;
mod picture;
mod reshape;
mod shaped;
mod titlebar;
mod window_place;

pub use app_icon::set_window_icon;
pub use battery::is_on_battery;
pub use date::write_date;
pub use display::{shows_hdr, watch_display};
pub use dock::Taskbar;
pub use effects::are_animations_on;
pub use end::run_until_end;
pub use floating::{FloatingPlace, float_window, set_floating_ratio};
pub use glow::paint_glow;
pub use on_top::{bring_to_front, can_stay_on_top, close_window, hide_window, is_window_hidden, keep_on_top};
pub use picture::picture;
pub use reshape::{OldShape, reshape_window};
pub use shaped::{change_shape, has_own_shape, narrow_window, standing, widen_window};
pub use titlebar::{buttons_left, buttons_right, double_click, small_window_buttons, titlebar, window_buttons};
pub use window_place::{Showing, WindowPlace, screen_room, set_smallest_size, show_window};

use crate::System;
// What both systems do in the same way, or not at all yet.
pub use crate::elsewhere::{
    BatteryWatch, Curtain, LastFrame, MovesWindow, display_on_screen, paint_filtered_video, paint_video,
    place_on_screen, request_present, set_shortcut_icons,
};

pub const SYSTEM: System = System {
    is_windows: false,
    has_command_key: true,
    has_menu_bar: true,
    has_glow: true,
    has_hdr: true,
    has_spheres: true,
    // The system moves the window into a space of its own, with the animation that people know from every other app.
    animates_full_screen: false,
    reshapes_windows: true,
    changes_icons: true,
    sees_through: false,
};
