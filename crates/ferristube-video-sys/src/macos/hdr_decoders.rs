use std::sync::OnceLock;

use ffmpeg_next::decoder::find_by_name;
use objc2_core_media::{CMVideoCodecType, kCMVideoCodecType_AV1, kCMVideoCodecType_VP9};
use objc2_video_toolbox::VTIsHardwareDecodeSupported;
#[cfg(target_os = "macos")]
use objc2_video_toolbox::VTRegisterSupplementalVideoDecoderIfAvailable as register;

use super::decoder::takes_videotoolbox;
use crate::HdrCodec;
#[cfg(target_os = "ios")]
use crate::ios::register;

static FOUND: OnceLock<HdrDecoders> = OnceLock::new();

// The system doesn't say how large a video can be. Every chip that decodes these codecs can do 4K.
const LARGEST: u32 = 3840 * 2160;

// What the graphics card decodes by itself. For both codecs, that includes 10 bits per color.
#[derive(Clone, Copy, Debug, Default)]
pub struct HdrDecoders {
    vp9: bool,
    av1: bool,
}

impl HdrDecoders {
    pub fn find() -> Self {
        *FOUND.get_or_init(|| Self {
            vp9: is_there(kCMVideoCodecType_VP9, "vp9"),
            av1: is_there(kCMVideoCodecType_AV1, "av1"),
        })
    }

    pub fn can_decode(&self, codec: HdrCodec, width: u32, height: u32) -> bool {
        let is_there = match codec {
            HdrCodec::Vp9 => self.vp9,
            HdrCodec::Av1 => self.av1,
        };
        is_there && width.saturating_mul(height) <= LARGEST
    }
}

fn is_there(codec: CMVideoCodecType, name: &str) -> bool {
    // SAFETY: the codec is never freed, and only looked at.
    if !find_by_name(name).is_some_and(|codec| takes_videotoolbox(unsafe { codec.as_ptr() })) {
        return false;
    }
    // SAFETY: both take any codec. The system leaves out some decoders until a program asks for them.
    unsafe {
        register(codec);
        VTIsHardwareDecodeSupported(codec)
    }
}
