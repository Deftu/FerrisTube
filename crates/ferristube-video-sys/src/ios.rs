use std::ffi::c_void;
use std::mem::transmute;
use std::sync::Once;

use libc::{RTLD_DEFAULT, dlsym};
use objc2_core_media::{CMVideoCodecType, kCMVideoCodecType_AV1, kCMVideoCodecType_VP9};

// FFmpeg is a part of the app itself here, and needs these.
#[link(name = "dav1d")]
#[link(name = "z")]
unsafe extern "C" {}

// Has the system get a decoder ready that it leaves out otherwise. That's in iOS since 26.2, and an app that names the
// function as usual can't be started on anything older.
//
// SAFETY: takes any codec.
pub unsafe fn register(codec: CMVideoCodecType) {
    // SAFETY: the name ends with a zero.
    let found: *mut c_void = unsafe { dlsym(RTLD_DEFAULT, c"VTRegisterSupplementalVideoDecoderIfAvailable".as_ptr()) };
    if !found.is_null() {
        // SAFETY: that's how VideoToolbox declares it.
        let register = unsafe { transmute::<*mut c_void, unsafe extern "C" fn(CMVideoCodecType)>(found) };
        // SAFETY: as the caller promises.
        unsafe { register(codec) };
    }
}

// Before the first video. Otherwise the processor decodes what the phone has hardware for.
pub fn get_ready() {
    static READY: Once = Once::new();
    READY.call_once(|| {
        for codec in [kCMVideoCodecType_VP9, kCMVideoCodecType_AV1] {
            // SAFETY: it takes any codec.
            unsafe { register(codec) };
        }
    });
}
