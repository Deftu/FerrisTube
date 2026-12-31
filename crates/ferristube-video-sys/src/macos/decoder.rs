use std::ptr::{NonNull, null, null_mut};

use ffmpeg_next::codec::Context as CodecContext;
use ffmpeg_next::ffi::{
    AVBufferRef, AVCodec, AVHWDeviceType, av_buffer_ref, av_buffer_unref, av_hwdevice_ctx_create, avcodec_get_hw_config,
};
use ffmpeg_next::format::Pixel;
use ffmpeg_next::frame::Video;
use objc2_core_foundation::CFRetained;
use objc2_core_video::{
    CVPixelBuffer, CVPixelBufferGetHeight, CVPixelBufferGetPixelFormatType, CVPixelBufferGetWidth,
    kCVPixelFormatType_420YpCbCr8BiPlanarFullRange as FULL_8,
    kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange as LIMITED_8,
    kCVPixelFormatType_420YpCbCr10BiPlanarFullRange as FULL_10,
    kCVPixelFormatType_420YpCbCr10BiPlanarVideoRange as LIMITED_10,
};

const KIND: AVHWDeviceType = AVHWDeviceType::AV_HWDEVICE_TYPE_VIDEOTOOLBOX;

// FFmpeg's way to the system's decoders. Whether they take a video only turns out once its decoder starts.
pub struct VideoToolbox(*mut AVBufferRef);

impl VideoToolbox {
    pub fn find() -> Option<Self> {
        // FFmpeg only does this on a Mac.
        #[cfg(target_os = "ios")]
        crate::ios::get_ready();
        let mut device = null_mut();
        // SAFETY: the out pointer outlives the call, and this kind of device takes no name and no options.
        let code = unsafe { av_hwdevice_ctx_create(&mut device, KIND, null(), null_mut(), 0) };
        // It stays empty if this fails.
        (code >= 0 && !device.is_null()).then_some(Self(device))
    }

    pub fn attach(&self, decoder: &mut CodecContext) {
        // SAFETY: the decoder owns the new reference.
        unsafe { (*decoder.as_mut_ptr()).hw_device_ctx = av_buffer_ref(self.0) };
    }
}

impl Drop for VideoToolbox {
    fn drop(&mut self) {
        // SAFETY: decoders hold their own references.
        unsafe { av_buffer_unref(&mut self.0) };
    }
}

// Whether this build of FFmpeg can hand the codec to VideoToolbox at all.
pub fn takes_videotoolbox(codec: *const AVCodec) -> bool {
    // SAFETY: the codec is one of FFmpeg's own, which are never freed, and the list ends with a null pointer.
    let configs = (0..).map_while(|index| unsafe { avcodec_get_hw_config(codec, index).as_ref() });
    configs.into_iter().any(|config| config.device_type == KIND)
}

// The picture inside of a hardware frame, if the renderer knows its format. FFmpeg always asks for buffers that Metal can
// read.
pub fn decoded(frame: &Video) -> Option<CFRetained<CVPixelBuffer>> {
    if frame.format() != Pixel::VIDEOTOOLBOX {
        return None;
    }
    // SAFETY: frames of this format hold a `CVPixelBuffer` in `data[3]`, which lives as long as they do.
    let buffer = unsafe { CFRetained::retain(NonNull::new((*frame.as_ptr()).data[3])?.cast::<CVPixelBuffer>()) };
    let is_known = matches!(CVPixelBufferGetPixelFormatType(&buffer), LIMITED_8 | FULL_8 | LIMITED_10 | FULL_10);
    // A larger buffer has rows or columns that don't belong to the picture.
    let fits = |side: usize, wanted: u32| side == wanted as usize || side == (wanted & !1) as usize;
    let is_whole =
        fits(CVPixelBufferGetWidth(&buffer), frame.width()) && fits(CVPixelBufferGetHeight(&buffer), frame.height());
    (is_known && is_whole).then_some(buffer)
}

pub fn has_ten_bits(buffer: &CVPixelBuffer) -> bool {
    matches!(CVPixelBufferGetPixelFormatType(buffer), LIMITED_10 | FULL_10)
}
