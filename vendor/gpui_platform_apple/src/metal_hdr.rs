// Written for FerrisTube. See PATCHES.md.
use gpui::{DisplayLight, HdrParams, VideoFrame, VideoTransfer};
use objc2::available;
use objc2_core_graphics::{CGColorSpace, kCGColorSpaceExtendedSRGB, kCGColorSpaceSRGB};
use objc2_metal::MTLPixelFormat;
use objc2_quartz_core::CAMetalLayer;
use parking_lot::Mutex;

/// Colors of a window in HDR. They have sRGB's curve like everything else, but go on above white and below black.
pub(crate) const HDR_FORMAT: MTLPixelFormat = MTLPixelFormat::RGBA16Float;
pub(crate) const SDR_FORMAT: MTLPixelFormat = MTLPixelFormat::BGRA8Unorm;

static LIGHTS: Mutex<Vec<(usize, DisplayLight)>> = Mutex::new(Vec::new());

/// What was last told about the display that shows this layer. Nothing if it can't show HDR.
pub fn display_light(layer: *const CAMetalLayer) -> Option<DisplayLight> {
    let lights = LIGHTS.lock();
    lights
        .iter()
        .find(|(of, _)| *of == layer as usize)
        .map(|(_, light)| *light)
}

/// Tells the layer's renderer about its display, from any thread. The next frame follows it.
pub fn set_display_light(layer: *const CAMetalLayer, light: Option<DisplayLight>) {
    let mut lights = LIGHTS.lock();
    lights.retain(|(of, _)| *of != layer as usize);
    lights.extend(light.map(|light| (layer as usize, light)));
}

/// Switches a layer between SDR and HDR. What it shows stays until the next frame is there, and everything that isn't
/// HDR looks the same in both.
pub(crate) fn set_hdr(layer: &CAMetalLayer, is_hdr: bool) {
    // SAFETY: both are constants of Core Graphics.
    let (format, space) = unsafe {
        if is_hdr {
            (HDR_FORMAT, kCGColorSpaceExtendedSRGB)
        } else {
            (SDR_FORMAT, kCGColorSpaceSRGB)
        }
    };
    layer.setPixelFormat(format);
    layer.setColorspace(CGColorSpace::with_name(Some(space)).as_deref());
    // An iPhone before iOS 16 never gets asked for HDR.
    if available!(ios = 16.0, macos = 10.11) {
        layer.setWantsExtendedDynamicRangeContent(is_hdr);
    }
}

/// Whether a scene with these videos has to be drawn in HDR.
pub(crate) fn wants_hdr(videos: &[Option<VideoFrame>], is_hdr: bool) -> bool {
    let shows_hdr = videos
        .iter()
        .flatten()
        .any(|frame| frame.transfer != VideoTransfer::Sdr);
    // A video has no picture for a moment while it seeks or changes its quality. The display would change its brightness
    // twice for that.
    shows_hdr || (is_hdr && videos.iter().any(Option::is_none))
}

/// In the order that the shaders take them. Nothing for a video in SDR.
pub(crate) fn hdr_rows(params: Option<HdrParams>) -> [[f32; 4]; 3] {
    params.map_or([[0.0; 4]; 3], |hdr| {
        [
            [hdr.white, hdr.source_peak, hdr.is_hlg, hdr.system_gamma],
            [
                hdr.source_signal,
                hdr.target_signal,
                hdr.knee,
                hdr.limit,
            ],
            [hdr.gain, hdr.offset, hdr.saturation, hdr.has_filter],
        ]
    })
}
