// Written for FerrisTube. See PATCHES.md.
use std::{any::Any, ffi::c_void, slice, sync::Arc};

use anyhow::{Context, Result};
use gpui::{Bounds, Corners, ScaledPixels, VideoFilter, VideoFrame, point, size};
use parking_lot::Mutex;
use windows::Win32::Graphics::{
    Direct3D::{D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST, D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP},
    Direct3D11::{
        D3D11_BIND_INDEX_BUFFER, D3D11_BIND_SHADER_RESOURCE, D3D11_BUFFER_DESC,
        D3D11_RESOURCE_MISC_BUFFER_STRUCTURED, D3D11_SUBRESOURCE_DATA, D3D11_USAGE_IMMUTABLE,
        ID3D11BlendState, ID3D11Buffer, ID3D11DepthStencilState, ID3D11Device, ID3D11SamplerState,
        ID3D11ShaderResourceView,
    },
    Dxgi::Common::{DXGI_FORMAT_R16_UNORM, DXGI_FORMAT_R16G16_UNORM, DXGI_FORMAT_R32_UINT},
};

use crate::directx_glow::{Program, SceneTarget, Target, blend, full_viewport};
use crate::directx_renderer::{
    DirectXRendererDevices, create_constant_buffer, set_pipeline_state,
    shader_resources::ShaderModule, update_buffer,
};
use crate::directx_video::{SharedTexture, VideoParams};

// The light around a video is much coarser than this.
const COPY_ROWS: f32 = 288.0;
const LONGEST_COPY: f32 = 1024.0;

/// Where a person looks, as directions that are 1 long.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SphereView {
    /// To the right on screen.
    pub right: [f32; 3],
    /// Up on screen.
    pub up: [f32; 3],
    /// To the middle of the screen. -Z is the front of the video.
    pub forward: [f32; 3],
    /// How far the end of the picture's longer side is from its middle, at a distance of 1.
    pub reach: f32,
}

/// What a video that goes all around a person is wrapped onto.
#[derive(Clone)]
pub enum SphereSurface {
    /// An equirectangular picture.
    Globe {
        /// Left, top, width and height of the part of the globe that the picture has.
        covers: [f32; 4],
    },
    /// Triangles.
    Mesh {
        /// The place of each corner, and where that is in the eye's part of the picture.
        corners: Arc<[[f32; 5]]>,
        /// Three for each triangle.
        indices: Arc<[u32]>,
    },
}

/// A view into such a video.
#[derive(Clone)]
pub struct SphereLook {
    /// What the picture is wrapped onto.
    pub surface: SphereSurface,
    /// Left, top, width and height of the part of the picture that shows.
    pub eye: [f32; 4],
    /// Where the person looks.
    pub view: SphereView,
}

/// Draws a video that goes all around a person. A [`gpui::VideoSource`] asks for it by giving this
/// as the `keepalive` of its frames.
pub struct SphereVideo {
    pub(crate) filter: VideoFilter,
    held: Mutex<Option<(SphereLook, Arc<dyn Any + Send + Sync>)>>,
}

impl SphereVideo {
    /// A video that `filter` changes.
    pub fn new(filter: VideoFilter) -> Self {
        Self {
            filter,
            held: Mutex::new(None),
        }
    }

    /// Says how the current frame shows, and keeps what it needs alive in place of the frame before it.
    pub fn hold(&self, look: SphereLook, keepalive: Arc<dyn Any + Send + Sync>) {
        *self.held.lock() = Some((look, keepalive));
    }

    pub(crate) fn look(&self) -> Option<SphereLook> {
        self.held.lock().as_ref().map(|(look, _)| look.clone())
    }
}

#[derive(Clone, Copy)]
#[repr(C)]
struct SphereParams {
    right: [f32; 4],
    up: [f32; 4],
    forward: [f32; 4],
    eye: [f32; 4],
    covers: [f32; 4],
    black: [f32; 2],
    pad: [f32; 2],
}

impl SphereParams {
    fn new(look: &SphereLook, frame: &VideoFrame, aspect: f32) -> Self {
        let SphereView { right, up, forward, reach } = look.view;
        let (across, down) = (reach * aspect.min(1.0), reach / aspect.max(1.0));
        let with = |[x, y, z]: [f32; 3], w| [x, y, z, w];
        Self {
            right: with(right, across),
            up: with(up, down),
            forward: with(forward, 0.0),
            eye: look.eye,
            covers: match look.surface {
                SphereSurface::Globe { covers } => covers,
                SphereSurface::Mesh { .. } => [0.0; 4],
            },
            // P010 has its 10 bits at the upper end of 16.
            black: match (frame.ten_bit, frame.full_range) {
                (true, true) => [0.0, 512.0 * 64.0 / 65535.0],
                (true, false) => [64.0 * 64.0 / 65535.0, 512.0 * 64.0 / 65535.0],
                (false, true) => [0.0, 128.0 / 255.0],
                (false, false) => [16.0 / 255.0, 128.0 / 255.0],
            },
            pad: [0.0; 2],
        }
    }
}

struct MeshBuffers {
    // Another mesh can't get the same address while this is held.
    made_of: Arc<[[f32; 5]]>,
    corners: Option<ID3D11ShaderResourceView>,
    indices: ID3D11Buffer,
    count: u32,
}

/// What shows of a frame, small and still in the frame's own colors.
struct ViewCopy {
    luma: Target,
    chroma: Target,
    of: Option<(u64, SphereView)>,
}

pub(crate) struct SpherePipeline {
    // Only those that were needed.
    programs: Vec<(ShaderModule, Program)>,
    params: ID3D11Buffer,
    copy_params: ID3D11Buffer,
    replace: ID3D11BlendState,
    mesh: Option<MeshBuffers>,
    copy: Option<ViewCopy>,
}

impl SpherePipeline {
    pub(crate) fn new(device: &ID3D11Device) -> Result<Self> {
        Ok(Self {
            programs: Vec::new(),
            params: create_constant_buffer::<SphereParams>(device)?
                .context("sphere params buffer missing")?,
            copy_params: create_constant_buffer::<VideoParams>(device)?
                .context("video params buffer missing")?,
            replace: blend(device, None)?,
            mesh: None,
            copy: None,
        })
    }

    /// Draws into the bounds of the video params, which have to be bound like the rest of an ordinary video. The
    /// frame's texture has to be locked.
    pub(crate) fn draw(
        &mut self,
        devices: &DirectXRendererDevices,
        look: &SphereLook,
        frame: &VideoFrame,
        aspect: f32,
        is_hdr: bool,
        states: (&ID3D11BlendState, &ID3D11DepthStencilState),
    ) -> Result<()> {
        let (globe, mesh) = if is_hdr {
            (ShaderModule::HdrSphereVideo, ShaderModule::HdrMeshVideo)
        } else {
            (ShaderModule::SphereVideo, ShaderModule::MeshVideo)
        };
        self.wrap(devices, look, frame, aspect, (globe, mesh), states)
    }

    // A mesh goes onto black, because it can leave places out.
    fn wrap(
        &mut self,
        devices: &DirectXRendererDevices,
        look: &SphereLook,
        frame: &VideoFrame,
        aspect: f32,
        (globe, mesh): (ShaderModule, ShaderModule),
        (blend_state, depth_stencil_state): (&ID3D11BlendState, &ID3D11DepthStencilState),
    ) -> Result<()> {
        let context = &devices.device_context;
        self.prepare(&devices.device, globe)?;
        if let SphereSurface::Mesh { corners, indices } = &look.surface {
            self.prepare(&devices.device, mesh)?;
            let is_known = self.mesh.as_ref().is_some_and(|mesh| Arc::ptr_eq(&mesh.made_of, corners));
            if !is_known {
                self.mesh = Some(MeshBuffers::new(&devices.device, corners, indices)?);
            }
        } else {
            self.mesh = None;
        }

        update_buffer(context, &self.params, &[SphereParams::new(look, frame, aspect)])?;
        let params = [Some(self.params.clone())];
        // SAFETY: the buffer belongs to this device.
        unsafe {
            context.VSSetConstantBuffers(5, Some(&params));
            context.PSSetConstantBuffers(5, Some(&params));
        }
        let globe = self.program(globe)?;
        set_pipeline_state(
            context,
            &[None],
            D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP,
            &globe.vertex,
            &globe.fragment,
            blend_state,
            depth_stencil_state,
        );
        // SAFETY: everything that the shaders read is bound.
        unsafe { context.DrawInstanced(4, 1, 0, 0) };

        let Some(buffers) = &self.mesh else { return Ok(()) };
        let mesh = self.program(mesh)?;
        set_pipeline_state(
            context,
            slice::from_ref(&buffers.corners),
            D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST,
            &mesh.vertex,
            &mesh.fragment,
            blend_state,
            depth_stencil_state,
        );
        // SAFETY: as above, and the index buffer has `count` numbers.
        unsafe {
            context.IASetIndexBuffer(&buffers.indices, DXGI_FORMAT_R32_UINT, 0);
            context.DrawIndexed(buffers.count, 0, 0);
            context.IASetIndexBuffer(None, DXGI_FORMAT_R32_UINT, 0);
        }
        Ok(())
    }

    /// Copies what shows into small textures for the light around it. Returns their luma and chroma.
    pub(crate) fn copy(
        &mut self,
        devices: &DirectXRendererDevices,
        sampler: &[Option<ID3D11SamplerState>],
        look: &SphereLook,
        frame: &VideoFrame,
        aspect: f32,
        texture: &SharedTexture,
        depth_stencil_state: &ID3D11DepthStencilState,
    ) -> Result<[&Option<ID3D11ShaderResourceView>; 2]> {
        let rows = COPY_ROWS.min(LONGEST_COPY / aspect);
        let wanted = [(rows * aspect).round().max(1.0) as u32, rows.round().max(1.0) as u32];
        let mut copy = match self.copy.take().filter(|copy| copy.luma.size == wanted) {
            Some(copy) => copy,
            None => ViewCopy {
                luma: Target::new(&devices.device, wanted, DXGI_FORMAT_R16_UNORM)?,
                chroma: Target::new(&devices.device, wanted, DXGI_FORMAT_R16G16_UNORM)?,
                of: None,
            },
        };
        let of = Some((frame.id, look.view));
        if copy.of != of {
            let scene = SceneTarget::save(&devices.device_context);
            let drawn = self.draw_copy(devices, sampler, look, frame, aspect, texture, depth_stencil_state, &copy, &scene);
            scene.restore(&devices.device_context);
            drawn?;
            copy.of = of;
        }
        let copy = self.copy.insert(copy);
        Ok([&copy.luma.view, &copy.chroma.view])
    }

    fn draw_copy(
        &mut self,
        devices: &DirectXRendererDevices,
        sampler: &[Option<ID3D11SamplerState>],
        look: &SphereLook,
        frame: &VideoFrame,
        aspect: f32,
        texture: &SharedTexture,
        depth_stencil_state: &ID3D11DepthStencilState,
        copy: &ViewCopy,
        scene: &SceneTarget,
    ) -> Result<()> {
        let context = &devices.device_context;
        // The shaders count in pixels of the window, so the whole window stands for the whole copy.
        let [width, height] = scene.size();
        let window = Bounds::new(
            point(ScaledPixels(0.0), ScaledPixels(0.0)),
            size(ScaledPixels(width), ScaledPixels(height)),
        );
        let params = VideoParams::plain(window, window, Corners::default());
        update_buffer(context, &self.copy_params, &[params])?;
        let _lock = texture.lock()?;
        let params = [Some(self.copy_params.clone())];
        // SAFETY: every object belongs to this device, and the shared views are unbound before the lock ends.
        unsafe {
            context.OMSetRenderTargets(Some(&[copy.luma.render.clone(), copy.chroma.render.clone()]), None);
            context.RSSetViewports(Some(&[full_viewport(copy.luma.size)]));
            context.VSSetConstantBuffers(2, Some(&params));
            context.PSSetConstantBuffers(2, Some(&params));
            context.PSSetSamplers(0, Some(sampler));
            context.PSSetShaderResources(0, Some(slice::from_ref(&texture.luma)));
            context.PSSetShaderResources(4, Some(slice::from_ref(&texture.chroma)));
        }
        let replace = self.replace.clone();
        let modules = (ShaderModule::SphereCopy, ShaderModule::MeshCopy);
        let drawn = self.wrap(devices, look, frame, aspect, modules, (&replace, depth_stencil_state));
        // SAFETY: as above.
        unsafe {
            context.PSSetShaderResources(0, Some(&[None]));
            context.PSSetShaderResources(4, Some(&[None]));
        }
        drawn
    }

    fn prepare(&mut self, device: &ID3D11Device, module: ShaderModule) -> Result<()> {
        if !self.programs.iter().any(|(known, _)| *known == module) {
            self.programs.push((module, Program::new(device, module)?));
        }
        Ok(())
    }

    fn program(&self, module: ShaderModule) -> Result<&Program> {
        let known = self.programs.iter().find(|(known, _)| *known == module);
        known.map(|(_, program)| program).context("the shader isn't ready")
    }
}

impl MeshBuffers {
    fn new(device: &ID3D11Device, corners: &Arc<[[f32; 5]]>, indices: &Arc<[u32]>) -> Result<Self> {
        let list = buffer(device, corners, D3D11_BIND_SHADER_RESOURCE.0, D3D11_RESOURCE_MISC_BUFFER_STRUCTURED.0)?;
        let mut view = None;
        // SAFETY: a structured buffer says itself how large its entries are.
        unsafe { device.CreateShaderResourceView(&list, None, Some(&mut view))? };
        Ok(Self {
            made_of: corners.clone(),
            corners: view,
            indices: buffer(device, indices, D3D11_BIND_INDEX_BUFFER.0, 0)?,
            count: indices.len() as u32,
        })
    }
}

fn buffer<T: Copy>(device: &ID3D11Device, content: &[T], bind: i32, misc: i32) -> Result<ID3D11Buffer> {
    let desc = D3D11_BUFFER_DESC {
        ByteWidth: size_of_val(content) as u32,
        Usage: D3D11_USAGE_IMMUTABLE,
        BindFlags: bind as u32,
        CPUAccessFlags: 0,
        MiscFlags: misc as u32,
        StructureByteStride: size_of::<T>() as u32,
    };
    let data = D3D11_SUBRESOURCE_DATA {
        pSysMem: content.as_ptr().cast::<c_void>(),
        ..Default::default()
    };
    let mut buffer = None;
    // SAFETY: `content` has as many bytes as the description says, and is copied during the call.
    unsafe { device.CreateBuffer(&desc, Some(&data), Some(&mut buffer))? };
    buffer.context("Direct3D gave no buffer")
}
