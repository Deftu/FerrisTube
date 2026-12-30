// Written for FerrisTube. See PATCHES.md.
use std::{
    any::Any,
    slice,
    sync::Arc,
    time::{Duration, Instant},
};

use anyhow::{Context, Result};
use gpui::{Bounds, HdrParams, PaintSurface, ScaledPixels, VideoFilter, VideoFrame};
use parking_lot::Mutex;
use windows::Win32::Graphics::{
    Direct3D::{D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST, D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP},
    Direct3D11::{
        D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE, D3D11_BLEND, D3D11_BLEND_BLEND_FACTOR,
        D3D11_BLEND_DESC, D3D11_BLEND_INV_BLEND_FACTOR, D3D11_BLEND_INV_SRC_ALPHA, D3D11_BLEND_ONE,
        D3D11_BLEND_OP_ADD, D3D11_COLOR_WRITE_ENABLE_ALL, D3D11_DEPTH_WRITE_MASK_ZERO,
        D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT, D3D11_VIEWPORT, ID3D11BlendState, ID3D11Buffer,
        ID3D11DepthStencilState, ID3D11DepthStencilView, ID3D11Device, ID3D11DeviceContext, ID3D11PixelShader,
        ID3D11RenderTargetView, ID3D11SamplerState, ID3D11ShaderResourceView, ID3D11VertexShader,
    },
    Dxgi::Common::{
        DXGI_FORMAT, DXGI_FORMAT_R16G16B16A16_FLOAT, DXGI_FORMAT_R32G32B32A32_FLOAT,
        DXGI_SAMPLE_DESC,
    },
};

use crate::directx_renderer::{
    DirectXRendererDevices, create_constant_buffer, create_depth_stencil_state,
    create_fragment_shader, create_vertex_shader, set_pipeline_state,
    shader_resources::{ShaderModule, ShaderStage, shader_bytes},
    update_buffer,
};
use crate::directx_sphere::{SphereLook, SphereView};
use crate::directx_video::SharedTexture;

const MAX_ROWS: f32 = 144.0;
const MAX_SIDE: f32 = 512.0;
// A blur this many texels wide leaves nothing smaller than a texel, and stays cheap.
const BLUR_TEXELS: f32 = 6.0;
// Where the shader stops blurring, in standard deviations.
const BLUR_END: f32 = 3.0;
// After a pause, a fade starts over instead of being over at once.
const LONGEST_STEP: f32 = 0.1;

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

/// Draws the light around a video instead of the video. A [`gpui::VideoSource`] asks for it by
/// giving this as the `keepalive` of its frames.
pub struct VideoGlow {
    look: GlowLook,
    filter: VideoFilter,
    opacity: f32,
    frame: Mutex<Option<Arc<dyn Any + Send + Sync>>>,
    sphere: Mutex<Option<(SphereLook, f32)>>,
}

impl VideoGlow {
    /// A light that looks like `look`, around a video that `filter` changes. Another `opacity` than
    /// before costs nothing.
    pub fn new(look: GlowLook, filter: VideoFilter, opacity: f32) -> Self {
        Self {
            look,
            filter,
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
    pad: [f32; 3],
}

pub(crate) struct Program {
    pub(crate) vertex: ID3D11VertexShader,
    pub(crate) fragment: ID3D11PixelShader,
}

/// Where the light comes from: a frame, or a copy of what shows of it, which needs no lock.
pub(crate) struct GlowSource<'a> {
    pub(crate) luma: &'a Option<ID3D11ShaderResourceView>,
    pub(crate) chroma: &'a Option<ID3D11ShaderResourceView>,
    pub(crate) shared: Option<&'a SharedTexture>,
    pub(crate) aspect: f32,
    pub(crate) view: Option<SphereView>,
}

struct HdrSpread {
    program: Program,
    params: ID3D11Buffer,
}

pub(crate) struct Target {
    pub(crate) size: [u32; 2],
    pub(crate) render: Option<ID3D11RenderTargetView>,
    pub(crate) view: Option<ID3D11ShaderResourceView>,
}

struct Targets {
    size: [u32; 2],
    spread: Target,
    blurred_across: Target,
    shown: Target,
}

struct Bars {
    targets: [Target; 2],
    current: usize,
}

pub(crate) struct GlowPipeline {
    find_bars: Program,
    spread: Program,
    hdr: Option<HdrSpread>,
    blur: Program,
    light: Program,
    params: ID3D11Buffer,
    replace: ID3D11BlendState,
    mix: ID3D11BlendState,
    over: ID3D11BlendState,
    depth_stencil_state: ID3D11DepthStencilState,
    targets: Option<Targets>,
    bars: Option<Bars>,
    last: Option<(u64, GlowLook, VideoFilter, Option<SphereView>)>,
    // While the last frame can't be written to again, the same id means the same picture.
    held: Option<Arc<dyn Any + Send + Sync>>,
    has_picture: bool,
    changed_at: Instant,
    drawn_at: Instant,
    is_used: bool,
}

impl GlowPipeline {
    pub(crate) fn new(device: &ID3D11Device) -> Result<Self> {
        let now = Instant::now();
        Ok(Self {
            find_bars: Program::new(device, ShaderModule::GlowBars)?,
            spread: Program::new(device, ShaderModule::GlowSpread)?,
            hdr: None,
            blur: Program::new(device, ShaderModule::GlowBlur)?,
            light: Program::new(device, ShaderModule::Glow)?,
            params: create_constant_buffer::<GlowParams>(device)?
                .context("glow params buffer missing")?,
            replace: blend(device, None)?,
            mix: blend(
                device,
                Some((D3D11_BLEND_BLEND_FACTOR, D3D11_BLEND_INV_BLEND_FACTOR)),
            )?,
            over: blend(device, Some((D3D11_BLEND_ONE, D3D11_BLEND_INV_SRC_ALPHA)))?,
            depth_stencil_state: create_depth_stencil_state(device, D3D11_DEPTH_WRITE_MASK_ZERO)?,
            targets: None,
            bars: None,
            last: None,
            held: None,
            has_picture: false,
            changed_at: now,
            drawn_at: now,
            is_used: false,
        })
    }

    /// Whether it was drawn since the last call.
    pub(crate) fn take_used(&mut self) -> bool {
        std::mem::take(&mut self.is_used)
    }

    /// The bars that the light covers in this scene.
    pub(crate) fn bars(&self) -> Option<&ID3D11ShaderResourceView> {
        self.bars
            .as_ref()
            .filter(|_| self.is_used && self.has_picture)?
            .view()
    }

    pub(crate) fn draw(
        &mut self,
        devices: &DirectXRendererDevices,
        sampler: &[Option<ID3D11SamplerState>],
        surface: &PaintSurface,
        frame: &VideoFrame,
        glow: &VideoGlow,
        source: &GlowSource<'_>,
    ) -> Result<()> {
        self.is_used = true;
        let look = glow.look;
        let margin = look.margin();
        let aspect = source.aspect;
        let area = [aspect / 2.0 + margin, 0.5 + margin];
        let texel = (look.blur / BLUR_TEXELS)
            .max(1.0 / MAX_ROWS)
            .max(2.0 * area[0].max(area[1]) / MAX_SIDE);
        let size = area.map(|half| (2.0 * half / texel).ceil().max(1.0) as u32);
        if self.targets.as_ref().is_none_or(|targets| targets.size != size) {
            self.targets = Some(Targets::new(&devices.device, size)?);
            self.has_picture = false;
            self.last = None;
        }
        if look.covers_bars != self.bars.is_some() {
            self.bars = if look.covers_bars {
                Some(Bars::new(devices)?)
            } else {
                None
            };
        }

        let now = Instant::now();
        let seconds = now
            .duration_since(self.drawn_at)
            .as_secs_f32()
            .min(LONGEST_STEP);
        let is_new = self.last != Some((frame.id, look, glow.filter, source.view));
        let is_fading =
            self.has_picture && now.duration_since(self.changed_at) < look.settle_time();
        let rows = frame.rgb_rows();
        // The light stays in SDR, or it would outshine the page.
        let hdr = HdrParams::new(frame.transfer, None, Some(glow.filter));
        self.prepare_hdr(devices, hdr)?;
        let params = GlowParams {
            bounds: surface.bounds,
            mask: surface.content_mask.bounds,
            rows: if hdr.is_some() { rows } else { glow.filter.apply(rows) },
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
            pad: [0.0; 3],
        };
        if is_new || is_fading {
            let scene = SceneTarget::save(&devices.device_context);
            let shaded = self.shade(devices, sampler, &params, rows, look, is_new.then_some(source), hdr.is_some());
            scene.restore(&devices.device_context);
            shaded?;
            self.has_picture = true;
            self.drawn_at = now;
            if is_new {
                self.changed_at = now;
                self.last = Some((frame.id, look, glow.filter, source.view));
                self.held = Some(frame.keepalive.clone());
            }
        }

        let targets = self.targets.as_ref().context("glow targets missing")?;
        self.bind(&devices.device_context, sampler, &params)?;
        set_pipeline_state(
            &devices.device_context,
            &[None],
            D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP,
            &self.light.vertex,
            &self.light.fragment,
            &self.over,
            &self.depth_stencil_state,
        );
        // SAFETY: every object belongs to this device, and the texture is unbound before anything
        // renders to it again.
        unsafe {
            let context = &devices.device_context;
            context.PSSetShaderResources(0, Some(slice::from_ref(&targets.shown.view)));
            context.DrawInstanced(4, 1, 0, 0);
            context.PSSetShaderResources(0, Some(&[None]));
        }
        Ok(())
    }

    // Nothing to do for a video in SDR.
    fn prepare_hdr(&mut self, devices: &DirectXRendererDevices, params: Option<HdrParams>) -> Result<()> {
        let Some(params) = params else { return Ok(()) };
        let hdr = match &self.hdr {
            Some(hdr) => hdr,
            None => self.hdr.insert(HdrSpread {
                program: Program::new(&devices.device, ShaderModule::HdrGlowSpread)?,
                params: create_constant_buffer::<HdrParams>(&devices.device)?
                    .context("HDR params buffer missing")?,
            }),
        };
        update_buffer(&devices.device_context, &hdr.params, &[params])?;
        let buffers = [Some(hdr.params.clone())];
        // SAFETY: the buffer belongs to this device.
        unsafe { devices.device_context.PSSetConstantBuffers(4, Some(&buffers)) };
        Ok(())
    }

    // Without a texture, the light only goes on following the last one.
    fn shade(
        &mut self,
        devices: &DirectXRendererDevices,
        sampler: &[Option<ID3D11SamplerState>],
        params: &GlowParams,
        plain_rows: [[f32; 4]; 3],
        look: GlowLook,
        source: Option<&GlowSource<'_>>,
        is_hdr: bool,
    ) -> Result<()> {
        let context = &devices.device_context;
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

        if let Some(source) = source {
            // A filter can make black bars grey, and they have to be found anyway.
            let has_other_rows = self.bars.is_some() && params.rows != plain_rows;
            if has_other_rows {
                let rows = plain_rows;
                self.bind(context, sampler, &GlowParams { rows, ..*params })?;
            } else {
                self.bind(context, sampler, params)?;
            }
            let lock = source.shared.map(SharedTexture::lock).transpose()?;
            if let Some(bars) = &mut self.bars {
                let views = [
                    source.luma.clone(),
                    source.chroma.clone(),
                    bars.view().cloned(),
                ];
                bars.current = 1 - bars.current;
                let target = &bars.targets[bars.current];
                cover(context, &self.find_bars, &self.replace, 1.0, target, &views);
            }
            if has_other_rows {
                self.bind(context, sampler, params)?;
            }
            let views = [
                source.luma.clone(),
                source.chroma.clone(),
                self.bars.as_ref().and_then(|bars| bars.view().cloned()),
            ];
            let hdr = self.hdr.as_ref().filter(|_| is_hdr);
            let spread = hdr.map_or(&self.spread, |hdr| &hdr.program);
            cover(context, spread, &self.replace, 1.0, &targets.spread, &views);
            drop(lock);

            self.bind(context, sampler, &blur_across)?;
            let views = [targets.spread.view.clone(), None, None];
            cover(context, &self.blur, &self.replace, 1.0, &targets.blurred_across, &views);
        }

        let share = if self.has_picture && !look.fade.is_zero() {
            1.0 - (-3.0 * params.seconds / look.fade.as_secs_f32()).exp()
        } else {
            1.0
        };
        self.bind(context, sampler, &blur_down)?;
        let views = [targets.blurred_across.view.clone(), None, None];
        cover(context, &self.blur, &self.mix, share, &targets.shown, &views);
        Ok(())
    }

    fn bind(
        &self,
        context: &ID3D11DeviceContext,
        sampler: &[Option<ID3D11SamplerState>],
        params: &GlowParams,
    ) -> Result<()> {
        update_buffer(context, &self.params, slice::from_ref(params))?;
        let buffers = [Some(self.params.clone())];
        // SAFETY: the buffer and the sampler belong to this device.
        unsafe {
            context.VSSetConstantBuffers(3, Some(&buffers));
            context.PSSetConstantBuffers(3, Some(&buffers));
            context.PSSetSamplers(0, Some(sampler));
        }
        Ok(())
    }
}

// `views` are the luma or colour texture, the chroma texture and the bars.
fn cover(
    context: &ID3D11DeviceContext,
    program: &Program,
    blend_state: &ID3D11BlendState,
    share: f32,
    target: &Target,
    views: &[Option<ID3D11ShaderResourceView>; 3],
) {
    let viewport = full_viewport(target.size);
    // SAFETY: every object belongs to this device. The target isn't bound for reading, because all
    // textures are unbound after each draw.
    unsafe {
        context.OMSetRenderTargets(Some(slice::from_ref(&target.render)), None);
        context.RSSetViewports(Some(&[viewport]));
        context.OMSetBlendState(blend_state, Some(&[share; 4]), u32::MAX);
        context.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
        context.VSSetShader(&program.vertex, None);
        context.PSSetShader(&program.fragment, None);
        context.PSSetShaderResources(0, Some(&views[..1]));
        context.PSSetShaderResources(4, Some(&views[1..]));
        context.Draw(3, 0);
        context.PSSetShaderResources(0, Some(&[None]));
        context.PSSetShaderResources(4, Some(&[None, None]));
    }
}

pub(crate) fn full_viewport(size: [u32; 2]) -> D3D11_VIEWPORT {
    D3D11_VIEWPORT {
        TopLeftX: 0.0,
        TopLeftY: 0.0,
        Width: size[0] as f32,
        Height: size[1] as f32,
        MinDepth: 0.0,
        MaxDepth: 1.0,
    }
}

pub(crate) struct SceneTarget {
    render: [Option<ID3D11RenderTargetView>; 1],
    depth: Option<ID3D11DepthStencilView>,
    viewport: D3D11_VIEWPORT,
}

impl SceneTarget {
    pub(crate) fn save(context: &ID3D11DeviceContext) -> Self {
        let mut saved = Self {
            render: [None],
            depth: None,
            viewport: D3D11_VIEWPORT::default(),
        };
        let mut viewports = 1;
        // SAFETY: the out pointers live through the calls, and there is room for one viewport.
        unsafe {
            context.OMGetRenderTargets(Some(&mut saved.render), Some(&mut saved.depth));
            context.RSGetViewports(&mut viewports, Some(&mut saved.viewport));
        }
        saved
    }

    /// In pixels.
    pub(crate) fn size(&self) -> [f32; 2] {
        [self.viewport.Width, self.viewport.Height]
    }

    pub(crate) fn restore(self, context: &ID3D11DeviceContext) {
        // SAFETY: these were bound to the same context before.
        unsafe {
            context.OMSetRenderTargets(Some(&self.render), self.depth.as_ref());
            context.RSSetViewports(Some(&[self.viewport]));
        }
    }
}

impl Program {
    pub(crate) fn new(device: &ID3D11Device, module: ShaderModule) -> Result<Self> {
        Ok(Self {
            vertex: create_vertex_shader(device, shader_bytes(module, ShaderStage::Vertex)?)?,
            fragment: create_fragment_shader(device, shader_bytes(module, ShaderStage::Fragment)?)?,
        })
    }
}

impl Target {
    pub(crate) fn new(device: &ID3D11Device, size: [u32; 2], format: DXGI_FORMAT) -> Result<Self> {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: size[0],
            Height: size[1],
            MipLevels: 1,
            ArraySize: 1,
            Format: format,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let (mut texture, mut render, mut view) = (None, None, None);
        // SAFETY: the description is complete, and the out pointers live through the calls.
        unsafe {
            device.CreateTexture2D(&desc, None, Some(&mut texture))?;
            let texture = texture.context("Direct3D gave no texture")?;
            device.CreateRenderTargetView(&texture, None, Some(&mut render))?;
            device.CreateShaderResourceView(&texture, None, Some(&mut view))?;
        }
        Ok(Self { size, render, view })
    }
}

impl Targets {
    fn new(device: &ID3D11Device, size: [u32; 2]) -> Result<Self> {
        let target = || Target::new(device, size, DXGI_FORMAT_R16G16B16A16_FLOAT);
        Ok(Self {
            size,
            spread: target()?,
            blurred_across: target()?,
            shown: target()?,
        })
    }
}

impl Bars {
    fn new(devices: &DirectXRendererDevices) -> Result<Self> {
        let target = || {
            let target = Target::new(&devices.device, [2, 1], DXGI_FORMAT_R32G32B32A32_FLOAT)?;
            let render = target.render.as_ref().context("Direct3D gave no target")?;
            // SAFETY: the target belongs to this device.
            unsafe {
                devices
                    .device_context
                    .ClearRenderTargetView(render, &[0.0; 4])
            };
            anyhow::Ok(target)
        };
        Ok(Self {
            targets: [target()?, target()?],
            current: 0,
        })
    }

    fn view(&self) -> Option<&ID3D11ShaderResourceView> {
        self.targets[self.current].view.as_ref()
    }
}

pub(crate) fn blend(
    device: &ID3D11Device,
    factors: Option<(D3D11_BLEND, D3D11_BLEND)>,
) -> Result<ID3D11BlendState> {
    let (source, destination) = factors.unwrap_or((D3D11_BLEND_ONE, D3D11_BLEND_INV_SRC_ALPHA));
    let mut desc = D3D11_BLEND_DESC::default();
    desc.RenderTarget[0].BlendEnable = factors.is_some().into();
    desc.RenderTarget[0].SrcBlend = source;
    desc.RenderTarget[0].DestBlend = destination;
    desc.RenderTarget[0].BlendOp = D3D11_BLEND_OP_ADD;
    desc.RenderTarget[0].SrcBlendAlpha = source;
    desc.RenderTarget[0].DestBlendAlpha = destination;
    desc.RenderTarget[0].BlendOpAlpha = D3D11_BLEND_OP_ADD;
    desc.RenderTarget[0].RenderTargetWriteMask = D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8;
    let mut state = None;
    // SAFETY: the description is complete, and the out pointer lives through the call.
    unsafe { device.CreateBlendState(&desc, Some(&mut state))? };
    state.context("Direct3D gave no blend state")
}
