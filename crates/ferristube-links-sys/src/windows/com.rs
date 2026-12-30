use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize};
use windows::core::PWSTR;

pub struct Com {
    is_ours: bool,
}

impl Com {
    pub fn start() -> Self {
        // SAFETY: paired with the call in `drop`, on the same thread because `Com` never leaves it. It fails if the
        // thread already runs COM in another way, which works as well.
        Self { is_ours: unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok() } }
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        if self.is_ours {
            // SAFETY: `start` succeeded, and every object made since is gone.
            unsafe { CoUninitialize() };
        }
    }
}

// SAFETY: the caller owns this string, which came from COM's allocator or is null.
pub unsafe fn take(text: PWSTR) -> Option<String> {
    if text.is_null() {
        return None;
    }
    // SAFETY: it ends with a null, and is copied before it is freed, once.
    unsafe {
        let copy = String::from_utf16_lossy(text.as_wide());
        CoTaskMemFree(Some(text.0.cast()));
        Some(copy)
    }
}
