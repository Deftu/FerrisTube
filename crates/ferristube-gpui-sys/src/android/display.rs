use gpui::{App, Window};
use gpui_renderer_wgpu::display_headroom;

// Whether the phone's display can show HDR. It only gets brighter once something in HDR is there.
pub fn shows_hdr(_: &Window) -> bool {
    display_headroom().is_some()
}

// The window follows its display by itself.
pub fn watch_display(_: &Window, _: &App) {}
