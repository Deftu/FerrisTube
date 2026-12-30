// Changed for FerrisTube. See PATCHES.md.
use std::ffi::c_void;

use anyhow::{Context, Result};
use gpui::{
    Bounds, Corners, DisplayLight, HdrParams, PaintSurface, ScaledPixels, VideoFilter, VideoFrame,
};
use gpui_util::ResultExt;
use windows::{
    Win32::{
        Foundation::{HANDLE, S_OK},
        Graphics::{
            Direct3D::{D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP, D3D11_SRV_DIMENSION_TEXTURE2D},
            Direct3D11::{
                D3D11_BLEND_DESC, D3D11_BLEND_ONE, D3D11_BLEND_OP_ADD, D3D11_BLEND_SRC1_ALPHA,
                D3D11_BLEND_SRC1_COLOR, D3D11_COLOR_WRITE_ENABLE_ALL, D3D11_DEPTH_WRITE_MASK_ZERO,
                D3D11_SHADER_RESOURCE_VIEW_DESC,
                D3D11_SHADER_RESOURCE_VIEW_DESC_0, D3D11_TEX2D_SRV, ID3D11BlendState, ID3D11Buffer,
                ID3D11DepthStencilState, ID3D11Device, ID3D11Device1, ID3D11PixelShader,
                ID3D11SamplerState, ID3D11ShaderResourceView, ID3D11Texture2D, ID3D11VertexShader,
            },
            Dxgi::{
                Common::{
                    DXGI_FORMAT, DXGI_FORMAT_R8_UNORM, DXGI_FORMAT_R8G8_UNORM, DXGI_FORMAT_R16_UNORM,
                    DXGI_FORMAT_R16G16_UNORM,
                },
                IDXGIKeyedMutex,
            },
        },
    },
    core::Interface,
};

use crate::directx_filter::FilteredVideo;
use crate::directx_glow::{GlowPipeline, GlowSource, VideoGlow};
use crate::directx_last_frame::{LastFrame, SeeThrough};
use crate::directx_renderer::{
    DirectXRendererDevices, create_blend_state, create_constant_buffer,
    create_depth_stencil_state, create_fragment_shader, create_vertex_shader, set_pipeline_state,
    shader_resources::{ShaderModule, ShaderStage, shader_bytes},
    update_buffer,
};
use crate::directx_sphere::{SphereLook, SpherePipeline, SphereVideo};

const IDLE_PICTURES: u64 = 32;
const WRITER_TIMEOUT_MS: u32 = 8;

#[repr(C)]
pub(crate) struct VideoParams {
    bounds: Bounds<ScaledPixels>,
    mask: Bounds<ScaledPixels>,
    corner_radii: Corners<ScaledPixels>,
    rows: [[f32; 4]; 3],
    chroma_offset: f32,
    has_bars: f32,
    sharpness: f32,
    pad: f32,
}

impl VideoParams {
    /// Without what only an ordinary video needs.
    pub(crate) fn plain(
        bounds: Bounds<ScaledPixels>,
        mask: Bounds<ScaledPixels>,
        corner_radii: Corners<ScaledPixels>,
    ) -> Self {
        Self {
            bounds,
            mask,
            corner_radii,
            rows: [[0.0; 4]; 3],
            chroma_offset: 0.0,
            has_bars: 0.0,
            sharpness: 0.0,
            pad: 0.0,
        }
    }
}

pub(crate) struct VideoPipeline {
    vertex: ID3D11VertexShader,
    fragment: ID3D11PixelShader,
    sharp_fragment: Option<ID3D11PixelShader>,
    last_frame: Option<LastFrameShaders>,
    see_through: Option<SeeThroughShaders>,
    hdr: Option<HdrShader>,
    params: ID3D11Buffer,
    blend_state: ID3D11BlendState,
    depth_stencil_state: ID3D11DepthStencilState,
    textures: Vec<SharedTexture>,
    glow: Option<GlowPipeline>,
    sphere: Option<SpherePipeline>,
    last_id: u64,
    pictures: u64,
    // Of the target, if it takes HDR.
    light: Option<DisplayLight>,
    has_hdr: bool,
}

pub(crate) struct SharedTexture {
    id: u64,
    mutex: IDXGIKeyedMutex,
    pub(crate) luma: Option<ID3D11ShaderResourceView>,
    pub(crate) chroma: Option<ID3D11ShaderResourceView>,
    last_picture: u64,
}

struct HdrShader {
    fragment: ID3D11PixelShader,
    params: ID3D11Buffer,
}

struct LastFrameShaders {
    vertex: ID3D11VertexShader,
    fragment: ID3D11PixelShader,
}

struct SeeThroughShaders {
    shaders: LastFrameShaders,
    blend_state: ID3D11BlendState,
}

pub(crate) struct TextureLock<'a>(&'a IDXGIKeyedMutex);

impl VideoPipeline {
    pub(crate) fn new(device: &ID3D11Device) -> Result<Self> {
        Ok(Self {
            vertex: create_vertex_shader(
                device,
                shader_bytes(ShaderModule::Video, ShaderStage::Vertex)?,
            )?,
            fragment: create_fragment_shader(
                device,
                shader_bytes(ShaderModule::Video, ShaderStage::Fragment)?,
            )?,
            sharp_fragment: None,
            last_frame: None,
            see_through: None,
            hdr: None,
            params: create_constant_buffer::<VideoParams>(device)?
                .context("video params buffer missing")?,
            blend_state: create_blend_state(device)?,
            depth_stencil_state: create_depth_stencil_state(device, D3D11_DEPTH_WRITE_MASK_ZERO)?,
            textures: Vec::new(),
            glow: None,
            sphere: None,
            last_id: 0,
            pictures: 0,
            light: None,
            has_hdr: false,
        })
    }

    /// Before every scene. `light` is the one of a target that takes HDR.
    pub(crate) fn begin_scene(&mut self, light: Option<DisplayLight>) {
        self.light = light;
        self.has_hdr = false;
    }

    /// Whether the scene had an HDR video.
    pub(crate) fn has_hdr(&self) -> bool {
        self.has_hdr
    }

    /// After every scene that is shown. One that is drawn aside says nothing about what's on screen.
    pub(crate) fn release_unused(&mut self, has_no_surfaces: bool) {
        if has_no_surfaces {
            self.textures.clear();
            self.sphere = None;
        }
        if self.glow.as_mut().is_some_and(|glow| !glow.take_used()) {
            self.glow = None;
        }
    }

    pub(crate) fn draw(
        &mut self,
        devices: &DirectXRendererDevices,
        sampler: &[Option<ID3D11SamplerState>],
        surfaces: &[PaintSurface],
    ) -> Result<()> {
        // SAFETY: the adapter outlives the call.
        let luid = unsafe { devices.adapter.GetDesc1() }?.AdapterLuid;
        let adapter = (i64::from(luid.HighPart) << 32) | i64::from(luid.LowPart);

        for surface in surfaces {
            let Some(frame) = surface.video.source.frame(adapter) else {
                continue;
            };
            // A frame that can't be shown must not take the rest of the window with it.
            if let Some(glow) = frame.keepalive.downcast_ref::<VideoGlow>() {
                self.draw_glow(devices, sampler, surface, &frame, glow)
                    .context("drawing the glow around a video")
                    .log_err();
                continue;
            }
            if let Some(last) = frame.keepalive.downcast_ref::<LastFrame>() {
                let radii = surface.video.corner_radii;
                let mask = surface.content_mask.bounds;
                self.draw_last_frame(devices, sampler, surface.bounds, mask, radii, last)
                    .context("drawing a window's last frame")
                    .log_err();
                continue;
            }
            if let Some(copy) = frame.keepalive.downcast_ref::<SeeThrough>() {
                self.draw_see_through(devices, sampler, surface, copy)
                    .context("drawing a window's last frame over something else")
                    .log_err();
                continue;
            }
            if let Some(sphere) = frame.keepalive.downcast_ref::<SphereVideo>() {
                self.draw_frame(devices, sampler, surface, &frame, Some(sphere.filter), sphere.look().as_ref())
                    .context("drawing a video all around the person")
                    .log_err();
                continue;
            }
            let filtered = frame.keepalive.downcast_ref::<FilteredVideo>();
            let filter = filtered.map(|filtered| filtered.filter);
            self.draw_frame(devices, sampler, surface, &frame, filter, None)
                .context("drawing a video frame")
                .log_err();
        }

        let pictures = self.pictures;
        self.textures
            .retain(|texture| pictures - texture.last_picture <= IDLE_PICTURES);
        Ok(())
    }

    fn texture(&mut self, device: &ID3D11Device, frame: &VideoFrame) -> Result<usize> {
        let index = match self.textures.iter().position(|t| t.id == frame.id) {
            Some(index) => index,
            None => {
                self.textures.push(SharedTexture::open(device, frame)?);
                self.textures.len() - 1
            }
        };
        // Drawing the same picture again must not make the others look unused.
        if self.last_id != frame.id {
            self.last_id = frame.id;
            self.pictures += 1;
        }
        self.textures[index].last_picture = self.pictures;
        Ok(index)
    }

    fn draw_glow(
        &mut self,
        devices: &DirectXRendererDevices,
        sampler: &[Option<ID3D11SamplerState>],
        surface: &PaintSurface,
        frame: &VideoFrame,
        glow: &VideoGlow,
    ) -> Result<()> {
        let index = self.texture(&devices.device, frame)?;
        let pipeline = match &mut self.glow {
            Some(pipeline) => pipeline,
            None => self.glow.insert(GlowPipeline::new(&devices.device)?),
        };
        let texture = &self.textures[index];
        let source = match glow.sphere() {
            None => GlowSource {
                luma: &texture.luma,
                chroma: &texture.chroma,
                shared: Some(texture),
                aspect: frame.size.width.0.max(1) as f32 / frame.size.height.0.max(1) as f32,
                view: None,
            },
            Some((look, aspect)) => {
                let sphere = match &mut self.sphere {
                    Some(sphere) => sphere,
                    None => self.sphere.insert(SpherePipeline::new(&devices.device)?),
                };
                let states = &self.depth_stencil_state;
                let [luma, chroma] = sphere.copy(devices, sampler, &look, frame, aspect, texture, states)?;
                GlowSource { luma, chroma, shared: None, aspect, view: Some(look.view) }
            }
        };
        pipeline.draw(devices, sampler, surface, frame, glow, &source)
    }

    pub(crate) fn draw_last_frame(
        &mut self,
        devices: &DirectXRendererDevices,
        sampler: &[Option<ID3D11SamplerState>],
        bounds: Bounds<ScaledPixels>,
        mask: Bounds<ScaledPixels>,
        corner_radii: Corners<ScaledPixels>,
        last: &LastFrame,
    ) -> Result<()> {
        let Some(texture) = last.texture() else {
            return Ok(());
        };
        let shaders = match &self.last_frame {
            Some(shaders) => shaders,
            None => {
                let shaders = LastFrameShaders::new(&devices.device, ShaderModule::LastFrame)?;
                self.last_frame.insert(shaders)
            }
        };
        let context = &devices.device_context;
        update_buffer(
            context,
            &self.params,
            &[VideoParams {
                bounds,
                mask,
                corner_radii,
                rows: [[0.0; 4]; 3],
                chroma_offset: 0.0,
                has_bars: 0.0,
                sharpness: 0.0,
                pad: 0.0,
            }],
        )?;
        set_pipeline_state(
            context,
            &[None],
            D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP,
            &shaders.vertex,
            &shaders.fragment,
            &self.blend_state,
            &self.depth_stencil_state,
        );
        let params = [Some(self.params.clone())];
        // SAFETY: every object belongs to this device, and the texture is unbound again, so that
        // nothing but `last` keeps it.
        unsafe {
            context.VSSetConstantBuffers(2, Some(&params));
            context.PSSetConstantBuffers(2, Some(&params));
            context.PSSetSamplers(0, Some(sampler));
            context.PSSetShaderResources(0, Some(&[Some(texture)]));
            context.DrawInstanced(4, 1, 0, 0);
            context.PSSetShaderResources(0, Some(&[None]));
        }
        Ok(())
    }

    fn draw_see_through(
        &mut self,
        devices: &DirectXRendererDevices,
        sampler: &[Option<ID3D11SamplerState>],
        surface: &PaintSurface,
        copy: &SeeThrough,
    ) -> Result<()> {
        let Some((on_black, on_white)) = copy.frame.texture().zip(copy.frame.on_white()) else {
            return Ok(());
        };
        let see_through = match &self.see_through {
            Some(see_through) => see_through,
            None => self.see_through.insert(SeeThroughShaders {
                shaders: LastFrameShaders::new(&devices.device, ShaderModule::SeeThrough)?,
                blend_state: create_see_through_blend_state(&devices.device)?,
            }),
        };
        let context = &devices.device_context;
        let hole = copy.hole;
        update_buffer(
            context,
            &self.params,
            &[VideoParams {
                bounds: surface.bounds,
                mask: surface.content_mask.bounds,
                corner_radii: surface.video.corner_radii,
                rows: [
                    [hole.origin.x.0, hole.origin.y.0, hole.size.width.0, hole.size.height.0],
                    [copy.hole_radius.0, copy.opacity, 0.0, 0.0],
                    [0.0; 4],
                ],
                chroma_offset: 0.0,
                has_bars: 0.0,
                sharpness: 0.0,
                pad: 0.0,
            }],
        )?;
        set_pipeline_state(
            context,
            &[None],
            D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP,
            &see_through.shaders.vertex,
            &see_through.shaders.fragment,
            &see_through.blend_state,
            &self.depth_stencil_state,
        );
        let params = [Some(self.params.clone())];
        // SAFETY: every object belongs to this device, and the textures are unbound again, so that
        // nothing but `copy` keeps them.
        unsafe {
            context.VSSetConstantBuffers(2, Some(&params));
            context.PSSetConstantBuffers(2, Some(&params));
            context.PSSetSamplers(0, Some(sampler));
            context.PSSetShaderResources(0, Some(&[Some(on_black)]));
            context.PSSetShaderResources(5, Some(&[Some(on_white)]));
            context.DrawInstanced(4, 1, 0, 0);
            context.PSSetShaderResources(0, Some(&[None]));
            context.PSSetShaderResources(5, Some(&[None]));
        }
        Ok(())
    }

    fn draw_frame(
        &mut self,
        devices: &DirectXRendererDevices,
        sampler: &[Option<ID3D11SamplerState>],
        surface: &PaintSurface,
        frame: &VideoFrame,
        filter: Option<VideoFilter>,
        sphere: Option<&SphereLook>,
    ) -> Result<()> {
        let context = &devices.device_context;
        let index = self.texture(&devices.device, frame)?;
        let rows = frame.rgb_rows();
        let hdr = HdrParams::new(frame.transfer, self.light, filter);
        self.has_hdr |= hdr.is_some();
        if hdr.is_some() && self.hdr.is_none() {
            let bytes = shader_bytes(ShaderModule::HdrVideo, ShaderStage::Fragment)?;
            self.hdr = Some(HdrShader {
                fragment: create_fragment_shader(&devices.device, bytes)?,
                params: create_constant_buffer::<HdrParams>(&devices.device)?
                    .context("HDR params buffer missing")?,
            });
        }
        let sharpness = filter.map_or(0.0, |filter| filter.sharpness);
        if sharpness > 0.0 && hdr.is_none() && sphere.is_none() && self.sharp_fragment.is_none() {
            let bytes = shader_bytes(ShaderModule::SharpVideo, ShaderStage::Fragment)?;
            self.sharp_fragment = Some(create_fragment_shader(&devices.device, bytes)?);
        }
        let special = match &self.hdr {
            Some(shader) if hdr.is_some() => Some(&shader.fragment),
            _ => self.sharp_fragment.as_ref().filter(|_| sharpness > 0.0),
        };
        let texture = &self.textures[index];
        let bars = self.glow.as_ref().filter(|_| sphere.is_none()).and_then(GlowPipeline::bars);

        update_buffer(
            context,
            &self.params,
            &[VideoParams {
                bounds: surface.bounds,
                mask: surface.content_mask.bounds,
                corner_radii: surface.video.corner_radii,
                // The numbers of an HDR video aren't colors yet, so its shader has the filter.
                rows: filter.filter(|_| hdr.is_none()).map_or(rows, |filter| filter.apply(rows)),
                chroma_offset: 0.5 / (frame.size.width.0.max(1) as f32),
                has_bars: if bars.is_some() { 1.0 } else { 0.0 },
                sharpness,
                pad: 0.0,
            }],
        )?;

        if let Some((shader, hdr)) = self.hdr.as_ref().zip(hdr) {
            update_buffer(context, &shader.params, &[hdr])?;
            // SAFETY: the buffer belongs to this device.
            unsafe { context.PSSetConstantBuffers(4, Some(&[Some(shader.params.clone())])) };
        }

        let _lock = texture.lock()?;
        set_pipeline_state(
            context,
            &[None],
            D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP,
            &self.vertex,
            special.unwrap_or(&self.fragment),
            &self.blend_state,
            &self.depth_stencil_state,
        );
        let params = [Some(self.params.clone())];
        // SAFETY: every object belongs to this device, and the shared views are unbound before the
        // lock ends.
        unsafe {
            context.VSSetConstantBuffers(2, Some(&params));
            context.PSSetConstantBuffers(2, Some(&params));
            context.PSSetSamplers(0, Some(sampler));
            context.PSSetShaderResources(0, Some(std::slice::from_ref(&texture.luma)));
            context.PSSetShaderResources(4, Some(&[texture.chroma.clone(), bars.cloned()]));
        }
        let drawn = match sphere {
            None => {
                // SAFETY: everything that the shaders read is bound.
                unsafe { context.DrawInstanced(4, 1, 0, 0) };
                Ok(())
            }
            Some(look) => {
                let pipeline = match &mut self.sphere {
                    Some(pipeline) => pipeline,
                    None => self.sphere.insert(SpherePipeline::new(&devices.device)?),
                };
                let place = surface.bounds.size;
                let aspect = place.width.0.max(1.0) / place.height.0.max(1.0);
                let states = (&self.blend_state, &self.depth_stencil_state);
                pipeline.draw(devices, look, frame, aspect, hdr.is_some(), states)
            }
        };
        // SAFETY: as above.
        unsafe {
            context.PSSetShaderResources(0, Some(&[None]));
            context.PSSetShaderResources(4, Some(&[None, None]));
        }
        drawn
    }
}

impl LastFrameShaders {
    fn new(device: &ID3D11Device, module: ShaderModule) -> Result<Self> {
        Ok(Self {
            vertex: create_vertex_shader(device, shader_bytes(module, ShaderStage::Vertex)?)?,
            fragment: create_fragment_shader(device, shader_bytes(module, ShaderStage::Fragment)?)?,
        })
    }
}

// The shader says for each color how much of what is there already shows through, as for subpixel text.
fn create_see_through_blend_state(device: &ID3D11Device) -> Result<ID3D11BlendState> {
    let mut desc = D3D11_BLEND_DESC::default();
    let target = &mut desc.RenderTarget[0];
    target.BlendEnable = true.into();
    target.SrcBlend = D3D11_BLEND_ONE;
    target.DestBlend = D3D11_BLEND_SRC1_COLOR;
    target.BlendOp = D3D11_BLEND_OP_ADD;
    target.SrcBlendAlpha = D3D11_BLEND_ONE;
    target.DestBlendAlpha = D3D11_BLEND_SRC1_ALPHA;
    target.BlendOpAlpha = D3D11_BLEND_OP_ADD;
    target.RenderTargetWriteMask = D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8;
    let mut state = None;
    // SAFETY: the description is complete, and the out pointer lives through the call.
    unsafe { device.CreateBlendState(&desc, Some(&mut state))? };
    state.context("Direct3D gave no blend state")
}

impl SharedTexture {
    fn open(device: &ID3D11Device, frame: &VideoFrame) -> Result<Self> {
        let device: ID3D11Device1 = device.cast()?;
        // SAFETY: `frame.keepalive` keeps the handle open.
        let texture: ID3D11Texture2D =
            unsafe { device.OpenSharedResource1(HANDLE(frame.handle as *mut c_void)) }
                .context("opening the shared texture")?;
        let plane = |format: DXGI_FORMAT| {
            let desc = D3D11_SHADER_RESOURCE_VIEW_DESC {
                Format: format,
                ViewDimension: D3D11_SRV_DIMENSION_TEXTURE2D,
                Anonymous: D3D11_SHADER_RESOURCE_VIEW_DESC_0 {
                    Texture2D: D3D11_TEX2D_SRV {
                        MostDetailedMip: 0,
                        MipLevels: 1,
                    },
                },
            };
            let mut view = None;
            // SAFETY: the description matches the texture's type, and the format picks a plane.
            unsafe { device.CreateShaderResourceView(&texture, Some(&desc), Some(&mut view)) }
                .map(|()| view)
        };
        let (luma, chroma) = if frame.ten_bit {
            (DXGI_FORMAT_R16_UNORM, DXGI_FORMAT_R16G16_UNORM)
        } else {
            (DXGI_FORMAT_R8_UNORM, DXGI_FORMAT_R8G8_UNORM)
        };
        Ok(Self {
            id: frame.id,
            mutex: texture.cast()?,
            luma: plane(luma)?,
            chroma: plane(chroma)?,
            last_picture: 0,
        })
    }

    pub(crate) fn lock(&self) -> Result<TextureLock<'_>> {
        // SAFETY: the raw call is used because windows-rs reports a timeout as success.
        let acquired = unsafe {
            (Interface::vtable(&self.mutex).AcquireSync)(
                Interface::as_raw(&self.mutex),
                0,
                WRITER_TIMEOUT_MS,
            )
        };
        anyhow::ensure!(acquired == S_OK, "the frame is still being written");
        Ok(TextureLock(&self.mutex))
    }
}

impl Drop for TextureLock<'_> {
    fn drop(&mut self) {
        // SAFETY: the mutex was acquired to make this lock.
        unsafe { self.0.ReleaseSync(0) }
            .context("releasing a video frame")
            .log_err();
    }
}
