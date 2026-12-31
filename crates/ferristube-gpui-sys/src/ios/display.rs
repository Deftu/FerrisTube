use gpui::{App, Window};
use gpui_platform_apple::display_light;
use objc2_quartz_core::CAMetalLayer;
use objc2_ui_kit::UIView;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

// Whether the phone's display can show HDR. It only gets brighter once something in HDR is there.
pub fn shows_hdr(window: &Window) -> bool {
    let Ok(handle) = HasWindowHandle::window_handle(window) else { return false };
    let RawWindowHandle::UiKit(handle) = handle.as_raw() else { return false };
    // SAFETY: the view belongs to GPUI's window, which is alive while it's borrowed, and only the main thread has one.
    let view = unsafe { handle.ui_view.cast::<UIView>().as_ref() };
    view.layer().downcast_ref::<CAMetalLayer>().is_some_and(|layer| display_light(layer).is_some())
}

// The window follows its display by itself.
pub fn watch_display(_: &Window, _: &App) {}
