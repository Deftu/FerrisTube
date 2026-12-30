use raw_window_handle as rwh;
use std::ptr::NonNull;

/// An owned reference to an `ANativeWindow`.
#[derive(Debug)]
pub(crate) struct NativeWindow(NonNull<ndk_sys::ANativeWindow>);

// SAFETY: ANativeWindow is reference counted and safe to use from any thread.
unsafe impl Send for NativeWindow {}
// SAFETY: as above.
unsafe impl Sync for NativeWindow {}

impl NativeWindow {
    /// Takes ownership of a reference returned by `ANativeWindow_fromSurface`.
    pub(crate) fn from_owned(window: *mut ndk_sys::ANativeWindow) -> Option<Self> {
        NonNull::new(window).map(Self)
    }

    pub(crate) fn ptr(&self) -> *mut ndk_sys::ANativeWindow {
        self.0.as_ptr()
    }

    pub(crate) fn raw_handle(&self) -> rwh::RawWindowHandle {
        rwh::AndroidNdkWindowHandle::new(self.0.cast()).into()
    }
}

impl Clone for NativeWindow {
    fn clone(&self) -> Self {
        // SAFETY: the window is valid; acquire takes a new reference for the clone.
        unsafe { ndk_sys::ANativeWindow_acquire(self.ptr()) };
        Self(self.0)
    }
}

impl Drop for NativeWindow {
    fn drop(&mut self) {
        // SAFETY: releases the reference this value owns.
        unsafe { ndk_sys::ANativeWindow_release(self.ptr()) };
    }
}

impl rwh::HasWindowHandle for NativeWindow {
    fn window_handle(&self) -> Result<rwh::WindowHandle<'_>, rwh::HandleError> {
        // SAFETY: the handle borrows `self`, which keeps the window alive.
        Ok(unsafe { rwh::WindowHandle::borrow_raw(self.raw_handle()) })
    }
}

impl rwh::HasDisplayHandle for NativeWindow {
    fn display_handle(&self) -> Result<rwh::DisplayHandle<'_>, rwh::HandleError> {
        Ok(rwh::DisplayHandle::android())
    }
}
