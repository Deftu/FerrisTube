use super::native_window::NativeWindow;
use anyhow::{Context as _, Result, ensure};
use std::ptr::{NonNull, null_mut};

const SIDE: i32 = 16;
const IMAGES: i32 = 2;

/// A surface that nobody sees, for opening a window while the app has none.
pub(crate) struct StandIn {
    reader: NonNull<ndk_sys::AImageReader>,
}

impl StandIn {
    pub(crate) fn new() -> Result<Self> {
        let format = ndk_sys::AIMAGE_FORMATS::AIMAGE_FORMAT_RGBA_8888.0 as i32;
        let mut reader = null_mut();
        // SAFETY: the pointer outlives the call.
        let status = unsafe { ndk_sys::AImageReader_new(SIDE, SIDE, format, IMAGES, &mut reader) };
        ensure!(status.0 == 0, "Android gives no surface: {}", status.0);
        Ok(Self { reader: NonNull::new(reader).context("Android gives no surface")? })
    }

    pub(crate) fn window(&self) -> Result<NativeWindow> {
        let mut window = null_mut();
        // SAFETY: the reader is alive and owns the window, so the new reference is ours.
        unsafe {
            ndk_sys::AImageReader_getWindow(self.reader.as_ptr(), &mut window);
            ensure!(!window.is_null(), "the surface has no window");
            ndk_sys::ANativeWindow_acquire(window);
        }
        NativeWindow::from_owned(window).context("the surface has no window")
    }
}

impl Drop for StandIn {
    fn drop(&mut self) {
        // SAFETY: the reader is ours, and nothing draws into it any more.
        unsafe { ndk_sys::AImageReader_delete(self.reader.as_ptr()) };
    }
}
