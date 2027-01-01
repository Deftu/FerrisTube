use ferristube_gpui_sys::is_window_hidden;
use ferristube_link::Phase;
use gpui::{App, Bounds, Point, Window};

use crate::devices::Devices;
use crate::media_controls::OnAir;
use crate::navigation::Place;
use crate::page_menu::CONTEXT as MENU;
use crate::root::Root;

const FIELD: &str = "TextInput";

// A paused video counts, but not one that is over.
pub fn is_watching(root: &Root, window: &Window, cx: &App) -> bool {
    if window.is_fullscreen() || root.has_small_player() {
        return true;
    }
    let is_open_here = match root.place() {
        Place::Short(_) => !matches!(root.shorts().read(cx).on_air(cx), OnAir::Nothing),
        place if place.has_player() => {
            let player = root.player().read(cx);
            root.page().read(cx).is_counting_down(cx)
                || (!player.has_ended() && !matches!(player.on_air(), OnAir::Nothing))
        }
        _ => false,
    };
    is_open_here || is_watching_elsewhere(cx)
}

fn is_watching_elsewhere(cx: &App) -> bool {
    let there = Devices::of(cx).read(cx).on_bar(false).and_then(|there| there.playback);
    there.is_some_and(|playback| !matches!(playback.phase, Phase::Ended | Phase::Failed))
}

// Whether a menu or a dialog is open, or somebody types.
pub fn is_busy(root: &Root, window: &Window, cx: &App) -> bool {
    let whole = Bounds { origin: Point::default(), size: window.viewport_size() };
    root.is_menu_open()
        || root.has_open_panel(cx)
        || window.is_covered(whole)
        || window.context_stack().iter().any(|context| context.contains(FIELD) || context.contains(MENU))
}

pub fn is_in_front(window: &Window) -> bool {
    window.is_window_active() && !is_window_hidden(window)
}
