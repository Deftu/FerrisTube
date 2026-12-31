use ffmpeg_next::codec::Id;

// FFmpeg's name for the decoder that uses the hardware, where it isn't the usual one for the codec.
#[cfg(target_os = "android")]
pub fn hardware_decoder(codec: Id) -> Option<&'static str> {
    match codec {
        Id::H264 => Some("h264_mediacodec"),
        Id::VP9 => Some("vp9_mediacodec"),
        Id::AV1 => Some("av1_mediacodec"),
        _ => None,
    }
}

#[cfg(not(target_os = "android"))]
pub fn hardware_decoder(codec: Id) -> Option<&'static str> {
    // The usual one is dav1d.
    (codec == Id::AV1).then_some("av1")
}

// Whether a video's codec should be one that the hardware decodes, even if YouTube has it in a smaller one. An iPhone
// gets hot otherwise, and `HdrDecoders` knows there what the chip can do for every video, not only for HDR.
pub const GOES_BY_HARDWARE: bool = cfg!(target_os = "ios");
