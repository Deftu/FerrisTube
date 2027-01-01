mod app_icon;
mod battery;
mod curtain;
mod date;
mod display;
mod edges;
mod effects;
mod filter;
mod floating;
mod geometry;
mod glow;
mod last_frame;
mod last_threads;
mod moving;
mod on_top;
mod reshape;
mod shaped;
mod shortcuts;
mod sphere;
mod taskbar;
mod titlebar;
mod video;
mod window_place;

pub use app_icon::set_window_icon;
pub use battery::BatteryWatch;
pub use curtain::{Curtain, display_on_screen, place_on_screen};
pub use date::write_date;
pub use display::{shows_hdr, watch_display};
pub use effects::are_animations_on;
pub use filter::paint_filtered_video;
pub use floating::{FloatingPlace, float_window, set_floating_ratio};
pub use glow::paint_glow;
pub use last_frame::LastFrame;
pub use last_threads::hurry_last_threads;
pub use moving::MovesWindow;
pub use on_top::{bring_to_front, can_stay_on_top, close_window, hide_window, is_window_hidden, keep_on_top};
pub use reshape::{OldShape, reshape_window};
pub use shaped::{change_shape, has_own_shape, narrow_window, standing, widen_window};
pub use shortcuts::set_shortcut_icons;
pub use taskbar::Taskbar;
pub use titlebar::{buttons_left, buttons_right, small_window_buttons, titlebar, window_buttons};
pub use video::{paint_video, request_present};
pub use window_place::{Showing, WindowPlace, screen_room, set_smallest_size, show_window};

use crate::System;

pub const SYSTEM: System = System {
    is_windows: true,
    has_command_key: false,
    has_menu_bar: false,
    has_glow: true,
    has_hdr: true,
    has_spheres: true,
    animates_full_screen: true,
    reshapes_windows: true,
    changes_icons: true,
    sees_through: false,
};
