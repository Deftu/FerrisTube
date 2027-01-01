use gpui::{GpuSpecs, Window};

// For a log: the graphics card that draws this window, with its driver and the system's way to reach it.
pub fn graphics(window: &Window) -> String {
    let way = if cfg!(windows) {
        "Direct3D 11, "
    } else if cfg!(target_vendor = "apple") {
        "Metal, "
    } else {
        // The driver's name has it there.
        ""
    };
    let Some(GpuSpecs { is_software_emulated, device_name, driver_name, driver_info }) = window.gpu_specs() else {
        return format!("{way}unknown graphics card");
    };
    let note = if is_software_emulated { ", without a graphics card" } else { "" };
    format!("{way}{device_name}, driver {driver_name} {driver_info}{note}")
}
