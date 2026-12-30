use super::platform;
use gpui_renderer_wgpu::{WgpuRenderer, display_headroom, set_display_headroom};
use std::cell::Cell;

thread_local! {
    static REPORTED: Cell<Option<f32>> = const { Cell::new(None) };
}

/// What the display says. It counts once there is a renderer whose driver can show HDR too.
pub(crate) fn report(headroom: Option<f32>) {
    REPORTED.set(headroom);
}

/// Returns whether something is different now.
pub(crate) fn tell(renderer: &WgpuRenderer) -> bool {
    let headroom = REPORTED.get().filter(|_| renderer.can_show_hdr());
    let is_new = display_headroom() != headroom;
    if is_new {
        set_display_headroom(headroom);
    }
    is_new
}

/// Whether the window is in HDR right now, for the main thread. It only is while it shows an HDR video.
pub fn is_showing_hdr() -> bool {
    platform::with_current(|state| state.window()).flatten().is_some_and(|window| window.is_showing_hdr())
}
