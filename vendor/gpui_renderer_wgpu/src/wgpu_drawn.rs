// Written for FerrisTube. See PATCHES.md.
use wgpu::{Adapter, Device, TextureFormat, TextureFormatFeatureFlags, TextureUsages};

/// What the steps between a video and the window are drawn into. With OpenGL, many drivers can't draw into all of these,
/// and one texture that is refused takes the whole frame with it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct DrawnFormats {
    /// Of the light around a video.
    pub(crate) light: TextureFormat,
    /// Nothing if black bars can't be found here.
    pub(crate) bars: Option<TextureFormat>,
    /// Luma and chroma of a small copy.
    pub(crate) copy: [TextureFormat; 2],
}

impl DrawnFormats {
    pub(crate) fn of(adapter: &Adapter, device: &Device) -> Self {
        let can_draw = |format: TextureFormat, flags: TextureFormatFeatureFlags| {
            let features = adapter.get_texture_format_features(format);
            device.features().contains(format.required_features())
                && features.allowed_usages.contains(TextureUsages::TEXTURE_BINDING | TextureUsages::RENDER_ATTACHMENT)
                && features.flags.contains(flags)
        };
        let first = |formats: &[TextureFormat], flags| formats.iter().copied().find(|&format| can_draw(format, flags));
        let filterable = TextureFormatFeatureFlags::FILTERABLE;
        // Every device can draw into 8 bits, where the light has visible steps.
        let light = first(
            &[TextureFormat::Rgba16Float, TextureFormat::Rgba16Unorm],
            filterable | TextureFormatFeatureFlags::BLENDABLE,
        );
        // The shader keeps shares of the picture and half a second there, which all fit between 0 and 1.
        let bars = first(
            &[TextureFormat::Rgba32Float, TextureFormat::Rgba16Unorm, TextureFormat::Rgba16Float],
            TextureFormatFeatureFlags::empty(),
        );
        let copies = [
            [TextureFormat::R16Float, TextureFormat::Rg16Float],
            [TextureFormat::R16Unorm, TextureFormat::Rg16Unorm],
        ];
        let copy = copies.into_iter().find(|copy| copy.iter().all(|&format| can_draw(format, filterable)));
        Self {
            light: light.unwrap_or(TextureFormat::Rgba8Unorm),
            bars,
            copy: copy.unwrap_or([TextureFormat::R8Unorm, TextureFormat::Rg8Unorm]),
        }
    }
}
