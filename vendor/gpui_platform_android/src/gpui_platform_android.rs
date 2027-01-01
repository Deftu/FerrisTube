// Changed for FerrisTube. See PATCHES.md.
//! GPUI on Android.
//!
//! The Java host in `java/` owns the main loop. It passes the surface, frames, touches, keys and insets on,
//! and GPUI draws into its surface with wgpu. An app library calls [`android_main!`] with a function that
//! starts the app.

#[cfg(target_os = "android")]
mod android;

#[cfg(target_os = "android")]
pub use android::{
    AppFile, FrameSummary, Logcat, current_platform, frame_summary, is_showing_hdr, keep_gestures, on_load,
    open_app_file, refresh_rate,
};

/// Defines `JNI_OnLoad` for an app library. `$main` runs on the main thread when the first activity starts,
/// and returns the running app from `Application::run_embedded`.
///
/// Panics go to logcat under the tag `gpui`. So does everything logged once `$main` has returned, unless
/// `$main` installs a logger of its own.
#[cfg(target_os = "android")]
#[macro_export]
macro_rules! android_main {
    ($main:path) => {
        #[unsafe(no_mangle)]
        pub unsafe extern "system" fn JNI_OnLoad(
            vm: *mut ::std::ffi::c_void,
            _reserved: *mut ::std::ffi::c_void,
        ) -> i32 {
            // SAFETY: `vm` is the JavaVM pointer the runtime passes to JNI_OnLoad.
            unsafe { $crate::on_load(vm, $main) }
        }
    };
}
