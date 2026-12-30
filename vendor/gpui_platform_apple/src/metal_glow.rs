// Written for FerrisTube. See PATCHES.md.
use std::{
    any::Any,
    mem, ptr,
    sync::Arc,
    time::{Duration, Instant},
};

use anyhow::{Context, Result};
use gpui::{
    Bounds, HdrParams, PaintSurface, ScaledPixels, SphereLook, SphereView, VideoFilter, VideoFrame,
};
use objc2::{rc::Retained, runtime::ProtocolObject};
use objc2_foundation::NSString;
use objc2_metal::{
    MTLBlendFactor, MTLClearColor, MTLCommandBuffer, MTLCommandEncoder, MTLDevice, MTLLibrary,
    MTLLoadAction, MTLPixelFormat, MTLPrimitiveType, MTLRenderCommandEncoder,
    MTLRenderPassDescriptor, MTLRenderPipelineDescriptor, MTLRenderPipelineState, MTLStorageMode,
    MTLStoreAction, MTLTexture, MTLTextureDescriptor, MTLTextureUsage,
};
use parking_lot::Mutex;

use crate::metal_hdr::hdr_rows;
use crate::metal_renderer::GlowInputIndex;

type Pipeline = Retained<ProtocolObject<dyn MTLRenderPipelineState>>;
pub(crate) type Texture = Retained<ProtocolObject<dyn MTLTexture>>;

const MAX_ROWS: f32 = 144.0;
const MAX_SIDE: f32 = 512.0;
// A blur this many texels wide leaves nothing smaller than a texel, and stays cheap.
const BLUR_TEXELS: f32 = 6.0;
// Where the shader stops blurring, in standard deviations.
const BLUR_END: f32 = 3.0;
// After a pause, a fade starts over instead of being over at once.
const LONGEST_STEP: f32 = 0.1;
const LIGHT_FORMAT: MTLPixelFormat = MTLPixelFormat::RGBA16Float;
const BARS_FORMAT: MTLPixelFormat = MTLPixelFormat::RGBA32Float;

/// How the light around a picture looks. Lengths are in heights of the picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlowLook {
    /// How far the light goes before it is blurred.
    pub reach: f32,
    /// How much of the picture's edge the light repeats.
    pub edge: f32,
    /// Where the light starts to fade, counted from the picture's edge.
    pub fade_start: f32,
    /// The exponent of the fade.
    pub fade_power: f32,
    /// The standard deviation of the blur.
    pub blur: f32,
    /// 1 changes nothing.
    pub brightness: f32,
    /// 1 changes nothing.
    pub contrast: f32,
    /// 1 changes nothing.
    pub saturation: f32,
    /// How long the light takes to follow the picture.
    pub fade: Duration,
    /// Whether the light covers black bars inside the picture.
    pub covers_bars: bool,
}

impl GlowLook {
    /// How far the surface that shows the light has to go beyond the picture on each side.
    pub fn margin(&self) -> f32 {
        self.reach + BLUR_END * self.blur
    }

    /// How long the light keeps changing after the picture did.
    pub fn settle_time(&self) -> Duration {
        2 * self.fade
    }
}

/// Draws the light around a video instead of the video. A [`gpui::VideoSource`] asks for it by giving this as the
/// `keepalive` of its frames.
pub struct VideoGlow {
    look: GlowLook,
    opacity: f32,
    frame: Mutex<Option<Arc<dyn Any + Send + Sync>>>,
    sphere: Mutex<Option<(SphereLook, f32)>>,
}

impl VideoGlow {
    /// A light that looks like `look`. Another `opacity` than before costs nothing.
    pub fn new(look: GlowLook, opacity: f32) -> Self {
        Self {
            look,
            opacity,
            frame: Mutex::new(None),
            sphere: Mutex::new(None),
        }
    }

    /// Says what shows of the current frame, if the video goes all around the person, and the width of the place where
    /// it shows, divided by its height. The light then comes from there.
    pub fn look_into(&self, look: SphereLook, aspect: f32) {
        *self.sphere.lock() = Some((look, aspect));
    }

    pub(crate) fn sphere(&self) -> Option<(SphereLook, f32)> {
        self.sphere.lock().clone()
    }

    /// Keeps what the current frame needs alive, in place of the frame before it.
    pub fn hold(&self, keepalive: Arc<dyn Any + Send + Sync>) {
        *self.frame.lock() = Some(keepalive);
    }
}

#[derive(Clone, Copy)]
#[repr(C)]
struct GlowParams {
    bounds: Bounds<ScaledPixels>,
    mask: Bounds<ScaledPixels>,
    rows: [[f32; 4]; 3],
    picture: [f32; 2],
    area: [f32; 2],
    reach: f32,
    edge: f32,
    fade_start: f32,
    fade_power: f32,
    blur_step: [f32; 2],
    blur_sigma: f32,
    seconds: f32,
    brightness: f32,
    contrast: f32,
    saturation: f32,
    has_bars: f32,
    opacity: f32,
    is_hdr: f32,
    pad: [f32; 2],
    hdr: [[f32; 4]; 3],
}

const _: () = assert!(mem::size_of::<GlowParams>() == 208);

struct Targets {
    size: [u32; 2],
    spread: Texture,
    blurred_across: Texture,
    shown: Texture,
}

struct Bars {
    targets: [Texture; 2],
    current: usize,
}

/// The planes of a picture.
#[derive(Clone, Copy)]
pub(crate) struct Planes<'a> {
    pub luma: &'a ProtocolObject<dyn MTLTexture>,
    pub chroma: &'a ProtocolObject<dyn MTLTexture>,
}

/// Where the light comes from: a frame, or a copy of what shows of it.
pub(crate) struct GlowSource<'a> {
    pub planes: Planes<'a>,
    pub aspect: f32,
    pub view: Option<SphereView>,
}

pub(crate) struct GlowPipeline {
    find_bars: Pipeline,
    spread: Pipeline,
    blur: Pipeline,
    // The same, mixed with what was there before.
    follow: Pipeline,
    targets: Option<Targets>,
    bars: Option<Bars>,
    last: Option<(u64, GlowLook, Option<VideoFilter>, Option<SphereView>)>,
    has_picture: bool,
    changed_at: Instant,
    drawn_at: Instant,
    params: Option<GlowParams>,
}

impl GlowPipeline {
    pub(crate) fn new(
        device: &ProtocolObject<dyn MTLDevice>,
        library: &ProtocolObject<dyn MTLLibrary>,
    ) -> Result<Self> {
        let now = Instant::now();
        let pass = |fragment, format, blends| build_pass(device, library, fragment, format, blends);
        Ok(Self {
            find_bars: pass("glow_bars_fragment", BARS_FORMAT, false)?,
            spread: pass("glow_spread_fragment", LIGHT_FORMAT, false)?,
            blur: pass("glow_blur_fragment", LIGHT_FORMAT, false)?,
            follow: pass("glow_blur_fragment", LIGHT_FORMAT, true)?,
            targets: None,
            bars: None,
            last: None,
            has_picture: false,
            changed_at: now,
            drawn_at: now,
            params: None,
        })
    }

    /// The bars that the light covers in this scene.
    pub(crate) fn bars(&self) -> Option<&ProtocolObject<dyn MTLTexture>> {
        let bars = self.bars.as_ref().filter(|_| self.has_picture)?;
        Some(&bars.targets[bars.current])
    }

    /// Draws the light into textures of its own, before the pass for the window begins.
    pub(crate) fn prepare(
        &mut self,
        device: &ProtocolObject<dyn MTLDevice>,
        commands: &ProtocolObject<dyn MTLCommandBuffer>,
        surface: &PaintSurface,
        frame: &VideoFrame,
        glow: &VideoGlow,
        source: GlowSource,
    ) -> Result<()> {
        let look = glow.look;
        let margin = look.margin();
        let aspect = source.aspect;
        let area = [aspect / 2.0 + margin, 0.5 + margin];
        let texel = (look.blur / BLUR_TEXELS)
            .max(1.0 / MAX_ROWS)
            .max(2.0 * area[0].max(area[1]) / MAX_SIDE);
        let size = area.map(|half| (2.0 * half / texel).ceil().max(1.0) as u32);
        if self.targets.as_ref().is_none_or(|targets| targets.size != size) {
            self.targets = Some(Targets::new(device, size)?);
            self.has_picture = false;
            self.last = None;
        }
        if look.covers_bars != self.bars.is_some() {
            self.bars = if look.covers_bars {
                Some(Bars::new(device, commands)?)
            } else {
                None
            };
        }

        let now = Instant::now();
        let seconds = now
            .duration_since(self.drawn_at)
            .as_secs_f32()
            .min(LONGEST_STEP);
        let is_new = self.last != Some((frame.id, look, frame.filter, source.view));
        let is_fading =
            self.has_picture && now.duration_since(self.changed_at) < look.settle_time();
        let rows = frame.rgb_rows();
        // The light stays in SDR, or it would outshine the page.
        let hdr = HdrParams::new(frame.transfer, None, frame.filter);
        let params = GlowParams {
            bounds: surface.bounds,
            mask: surface.content_mask.bounds,
            rows: match frame.filter {
                Some(filter) if hdr.is_none() => filter.apply(rows),
                _ => rows,
            },
            picture: [aspect / 2.0, 0.5],
            area,
            reach: look.reach,
            edge: look.edge.max(0.001),
            fade_start: look.fade_start,
            fade_power: look.fade_power,
            blur_step: size.map(|side| 1.0 / side as f32),
            blur_sigma: 0.0,
            seconds,
            brightness: look.brightness,
            contrast: look.contrast,
            saturation: look.saturation,
            has_bars: if look.covers_bars { 1.0 } else { 0.0 },
            opacity: glow.opacity,
            is_hdr: if hdr.is_some() { 1.0 } else { 0.0 },
            pad: [0.0; 2],
            hdr: hdr_rows(hdr),
        };
        if is_new || is_fading {
            self.shade(commands, &params, rows, look, is_new.then_some(source.planes))?;
            self.has_picture = true;
            self.drawn_at = now;
            if is_new {
                self.changed_at = now;
                self.last = Some((frame.id, look, frame.filter, source.view));
            }
        }
        self.params = Some(params);
        Ok(())
    }

    // Without a picture, the light only goes on following the last one.
    fn shade(
        &mut self,
        commands: &ProtocolObject<dyn MTLCommandBuffer>,
        params: &GlowParams,
        plain_rows: [[f32; 4]; 3],
        look: GlowLook,
        picture: Option<Planes>,
    ) -> Result<()> {
        let targets = self.targets.as_ref().context("glow targets missing")?;
        let [across, down] = params.blur_step;
        let blur_across = GlowParams {
            blur_step: [across, 0.0],
            blur_sigma: look.blur / (2.0 * params.area[0] * across),
            ..*params
        };
        let blur_down = GlowParams {
            blur_step: [0.0, down],
            blur_sigma: look.blur / (2.0 * params.area[1] * down),
            ..*params
        };

        if let Some(Planes { luma, chroma }) = picture {
            if let Some(bars) = &mut self.bars {
                // A filter can make black bars grey, and they have to be found anyway.
                let plain = GlowParams { rows: plain_rows, ..*params };
                let next = 1 - bars.current;
                let textures = [Some(luma), None, Some(&*bars.targets[bars.current])];
                cover(commands, &self.find_bars, &bars.targets[next], &plain, textures, None)?;
                bars.current = next;
            }
            let bars = self.bars.as_ref().map(|bars| &*bars.targets[bars.current]);
            // The shader only reads the bars if there are any, but a texture has to be there.
            let textures = [Some(luma), Some(chroma), bars.or(Some(luma))];
            cover(commands, &self.spread, &targets.spread, params, textures, None)?;
            let textures = [Some(&*targets.spread), None, None];
            cover(commands, &self.blur, &targets.blurred_across, &blur_across, textures, None)?;
        }

        let textures = [Some(&*targets.blurred_across), None, None];
        if self.has_picture && !look.fade.is_zero() {
            let share = 1.0 - (-3.0 * params.seconds / look.fade.as_secs_f32()).exp();
            cover(commands, &self.follow, &targets.shown, &blur_down, textures, Some(share))
        } else {
            cover(commands, &self.blur, &targets.shown, &blur_down, textures, None)
        }
    }

    /// Draws what `prepare` made into the window, with a pipeline from [`build_light`].
    pub(crate) fn draw(
        &self,
        encoder: &ProtocolObject<dyn MTLRenderCommandEncoder>,
        light: &ProtocolObject<dyn MTLRenderPipelineState>,
        surface: &PaintSurface,
        glow: &VideoGlow,
    ) {
        let (Some(params), Some(targets)) = (&self.params, &self.targets) else {
            return;
        };
        let params = GlowParams {
            bounds: surface.bounds,
            mask: surface.content_mask.bounds,
            opacity: glow.opacity,
            ..*params
        };
        let index = GlowInputIndex::Params as usize;
        encoder.setRenderPipelineState(light);
        // SAFETY: Metal copies the parameters, whose layout matches the shaders', and the texture is no longer drawn
        // into in this command buffer.
        unsafe {
            let bytes = ptr::NonNull::from(&params).cast();
            let length = mem::size_of::<GlowParams>();
            encoder.setVertexBytes_length_atIndex(bytes, length, index);
            encoder.setFragmentBytes_length_atIndex(bytes, length, index);
            encoder.setFragmentTexture_atIndex(Some(&targets.shown), GlowInputIndex::Source as usize);
            encoder.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::TriangleStrip, 0, 4);
        }
    }
}

// `textures` are the luma or color texture, the chroma texture and the bars. With a share, only that much of the target
// is replaced.
fn cover(
    commands: &ProtocolObject<dyn MTLCommandBuffer>,
    pipeline: &ProtocolObject<dyn MTLRenderPipelineState>,
    target: &ProtocolObject<dyn MTLTexture>,
    params: &GlowParams,
    textures: [Option<&ProtocolObject<dyn MTLTexture>>; 3],
    share: Option<f32>,
) -> Result<()> {
    let load = if share.is_some() {
        MTLLoadAction::Load
    } else {
        MTLLoadAction::DontCare
    };
    let encoder = begin(commands, target, load)?;
    encoder.setRenderPipelineState(pipeline);
    if let Some(share) = share {
        encoder.setBlendColorRed_green_blue_alpha(share, share, share, share);
    }
    let slots = [
        GlowInputIndex::Source,
        GlowInputIndex::Chroma,
        GlowInputIndex::Bars,
    ];
    // SAFETY: Metal copies the parameters, whose layout matches the shaders'. None of the textures is the target.
    unsafe {
        encoder.setFragmentBytes_length_atIndex(
            ptr::NonNull::from(params).cast(),
            mem::size_of::<GlowParams>(),
            GlowInputIndex::Params as usize,
        );
        for (texture, slot) in textures.into_iter().zip(slots) {
            encoder.setFragmentTexture_atIndex(texture, slot as usize);
        }
        encoder.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::Triangle, 0, 3);
    }
    encoder.endEncoding();
    Ok(())
}

fn begin(
    commands: &ProtocolObject<dyn MTLCommandBuffer>,
    target: &ProtocolObject<dyn MTLTexture>,
    load: MTLLoadAction,
) -> Result<Retained<ProtocolObject<dyn MTLRenderCommandEncoder>>> {
    let pass = MTLRenderPassDescriptor::new();
    // SAFETY: index zero is within the pass's color attachments.
    let color = unsafe { pass.colorAttachments().objectAtIndexedSubscript(0) };
    color.setTexture(Some(target));
    color.setLoadAction(load);
    color.setClearColor(MTLClearColor { red: 0.0, green: 0.0, blue: 0.0, alpha: 0.0 });
    color.setStoreAction(MTLStoreAction::Store);
    commands
        .renderCommandEncoderWithDescriptor(&pass)
        .context("creating a render command encoder for the glow")
}

impl Targets {
    fn new(device: &ProtocolObject<dyn MTLDevice>, size: [u32; 2]) -> Result<Self> {
        let target = || new_target(device, size, LIGHT_FORMAT);
        Ok(Self {
            size,
            spread: target()?,
            blurred_across: target()?,
            shown: target()?,
        })
    }
}

impl Bars {
    fn new(
        device: &ProtocolObject<dyn MTLDevice>,
        commands: &ProtocolObject<dyn MTLCommandBuffer>,
    ) -> Result<Self> {
        let target = || -> Result<Texture> {
            let target = new_target(device, [2, 1], BARS_FORMAT)?;
            begin(commands, &target, MTLLoadAction::Clear)?.endEncoding();
            Ok(target)
        };
        Ok(Self {
            targets: [target()?, target()?],
            current: 0,
        })
    }
}

pub(crate) fn new_target(
    device: &ProtocolObject<dyn MTLDevice>,
    size: [u32; 2],
    format: MTLPixelFormat,
) -> Result<Texture> {
    let descriptor = MTLTextureDescriptor::new();
    // SAFETY: both sides are at least 1 and far below what any device takes.
    unsafe {
        descriptor.setWidth(size[0] as usize);
        descriptor.setHeight(size[1] as usize);
    }
    descriptor.setPixelFormat(format);
    descriptor.setUsage(MTLTextureUsage::RenderTarget | MTLTextureUsage::ShaderRead);
    descriptor.setStorageMode(MTLStorageMode::Private);
    device
        .newTextureWithDescriptor(&descriptor)
        .context("allocating a texture for the glow")
}

fn build_pass(
    device: &ProtocolObject<dyn MTLDevice>,
    library: &ProtocolObject<dyn MTLLibrary>,
    fragment: &str,
    format: MTLPixelFormat,
    blends: bool,
) -> Result<Pipeline> {
    let factors = blends.then_some([
        MTLBlendFactor::BlendColor,
        MTLBlendFactor::OneMinusBlendColor,
        MTLBlendFactor::BlendAlpha,
        MTLBlendFactor::OneMinusBlendAlpha,
    ]);
    build(device, library, ["glow_cover_vertex", fragment], format, MTLPixelFormat::Invalid, factors)
}

/// The pipeline that draws the light into a window with this format. Its colors are already multiplied by their alpha.
pub(crate) fn build_light(
    device: &ProtocolObject<dyn MTLDevice>,
    library: &ProtocolObject<dyn MTLLibrary>,
    format: MTLPixelFormat,
) -> Result<Pipeline> {
    let factors = [
        MTLBlendFactor::One,
        MTLBlendFactor::OneMinusSourceAlpha,
        MTLBlendFactor::One,
        MTLBlendFactor::OneMinusSourceAlpha,
    ];
    build(device, library, ["glow_vertex", "glow_fragment"], format, MTLPixelFormat::Depth32Float, Some(factors))
}

// `factors` are for the color of the source and the target, then for their alpha.
fn build(
    device: &ProtocolObject<dyn MTLDevice>,
    library: &ProtocolObject<dyn MTLLibrary>,
    functions: [&str; 2],
    format: MTLPixelFormat,
    depth: MTLPixelFormat,
    factors: Option<[MTLBlendFactor; 4]>,
) -> Result<Pipeline> {
    let function = |name: &str| {
        library
            .newFunctionWithName(&NSString::from_str(name))
            .with_context(|| format!("locating the shader {name}"))
    };
    let [vertex, fragment] = functions;
    let (vertex, shader) = (function(vertex)?, function(fragment)?);
    let descriptor = MTLRenderPipelineDescriptor::new();
    descriptor.setLabel(Some(&NSString::from_str(fragment)));
    descriptor.setVertexFunction(Some(&vertex));
    descriptor.setFragmentFunction(Some(&shader));
    descriptor.setDepthAttachmentPixelFormat(depth);
    // SAFETY: index zero is within the pipeline's color attachments.
    let color = unsafe { descriptor.colorAttachments().objectAtIndexedSubscript(0) };
    color.setPixelFormat(format);
    color.setBlendingEnabled(factors.is_some());
    if let Some([source, target, source_alpha, target_alpha]) = factors {
        color.setSourceRGBBlendFactor(source);
        color.setDestinationRGBBlendFactor(target);
        color.setSourceAlphaBlendFactor(source_alpha);
        color.setDestinationAlphaBlendFactor(target_alpha);
    }
    device
        .newRenderPipelineStateWithDescriptor_error(&descriptor)
        .with_context(|| format!("creating the pipeline for {fragment}"))
}
