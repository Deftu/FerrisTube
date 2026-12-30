use anyhow::{Context, Result};
use gpui::Window;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
use windows::Win32::UI::WindowsAndMessaging::{
    ICON_BIG, ICON_SMALL, IMAGE_ICON, LR_SHARED, LoadImageW, SM_CXICON, SM_CXSMICON, SendMessageW, WM_SETICON,
};
use windows::core::PCWSTR;

use crate::ProgramIcon;

pub fn set_window_icon(window: &Window, icon: ProgramIcon) -> Result<()> {
    let handle = HasWindowHandle::window_handle(window).ok().context("the window has no handle")?;
    let RawWindowHandle::Win32(handle) = handle.as_raw() else { return Ok(()) };
    let window = HWND(handle.hwnd.get() as *mut _);
    // SAFETY: GPUI's window is alive while it's borrowed. A small number in place of a name is how Windows takes
    // the number of a resource, and a shared icon is never freed, so the window can keep it.
    unsafe {
        let program = GetModuleHandleW(None)?;
        let dpi = GetDpiForWindow(window);
        for (kind, side) in [(ICON_BIG, SM_CXICON), (ICON_SMALL, SM_CXSMICON)] {
            let side = GetSystemMetricsForDpi(side, dpi);
            let name = PCWSTR(usize::from(icon.number) as *const u16);
            let image = LoadImageW(Some(program.into()), name, IMAGE_ICON, side, side, LR_SHARED)?;
            SendMessageW(window, WM_SETICON, Some(WPARAM(kind as usize)), Some(LPARAM(image.0 as isize)));
        }
    }
    Ok(())
}
