// Written for FerrisTube. See PATCHES.md.
use std::{mem::replace, num::NonZeroU64, sync::Arc};

use bytemuck::cast_slice;
use gpui::{
    PaintSurface, SphereLook, SphereParams, SphereSurface, SphereView, VideoFrame, VideoParams,
    sphere_copy_size,
};
use wgpu::{TextureFormat, TextureView, util::DeviceExt as _};

use crate::wgpu_glow::{GlowTools, target, uniform, video_group};

const COPY_FORMATS: [TextureFormat; 2] = [TextureFormat::R16Float, TextureFormat::Rg16Float];

#[derive(Clone)]
struct MeshBuffers {
    // Another mesh can't get the same address while this is held.
    made_of: Arc<[[f32; 5]]>,
    corners: wgpu::Buffer,
    indices: wgpu::Buffer,
    count: u32,
}

/// What shows of a frame, small and still in the frame's own colors.
struct ViewCopy {
    size: [u32; 2],
    luma: TextureView,
    chroma: TextureView,
    of: Option<(u64, SphereView)>,
}

struct Wrapping {
    globe: wgpu::RenderPipeline,
    mesh: wgpu::RenderPipeline,
}

/// One sphere of a frame, ready to draw.
pub(crate) struct WrappedVideo {
    video: wgpu::BindGroup,
    sphere: wgpu::BindGroup,
    mesh: Option<MeshBuffers>,
}

pub(crate) struct SpherePipeline {
    target_format: TextureFormat,
    window: Wrapping,
    // The same for the other one of SDR and HDR, once the window has changed between them.
    other_window: Option<Wrapping>,
    small: Wrapping,
    module: wgpu::ShaderModule,
    pipeline_layout: wgpu::PipelineLayout,
    layout: wgpu::BindGroupLayout,
    // One for each sphere of a frame, kept for the next frame.
    params: Vec<wgpu::Buffer>,
    used: usize,
    copy_video: wgpu::Buffer,
    copy_params: wgpu::Buffer,
    mesh: Option<MeshBuffers>,
    copy: Option<ViewCopy>,
}

impl SpherePipeline {
    pub(crate) fn new(tools: &GlowTools) -> Self {
        let device = tools.device;
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("sphere_shaders"),
            source: wgpu::ShaderSource::Wgsl(tools.sphere_shader.into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("sphere_layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: NonZeroU64::new(size_of::<SphereParams>() as u64),
                },
                count: None,
            }],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("sphere_pipeline_layout"),
            bind_group_layouts: &[Some(tools.globals_layout), Some(tools.videos_layout), Some(&layout)],
            immediate_size: 0,
        });
        let small = COPY_FORMATS.map(|format| Some(wgpu::ColorTargetState::from(format)));
        Self {
            target_format: tools.target_format,
            window: onto_window(tools, &pipeline_layout, &module),
            other_window: None,
            small: wrapping(
                device,
                &pipeline_layout,
                &module,
                ["fs_globe_copy", "fs_mesh_copy"],
                &small,
                None,
            ),
            module,
            pipeline_layout,
            layout,
            params: Vec::new(),
            used: 0,
            copy_video: uniform(device, "sphere_copy_video", size_of::<VideoParams>()),
            copy_params: uniform(device, "sphere_copy", size_of::<SphereParams>()),
            mesh: None,
            copy: None,
        }
    }

    /// Before each frame. False if the last one had no sphere.
    pub(crate) fn begin(&mut self, tools: &GlowTools) -> bool {
        self.params.truncate(self.used);
        self.used = 0;
        if self.target_format != tools.target_format {
            let next = self.other_window.take();
            let next = next.unwrap_or_else(|| onto_window(tools, &self.pipeline_layout, &self.module));
            self.other_window = Some(replace(&mut self.window, next));
            self.target_format = tools.target_format;
        }
        !self.params.is_empty()
    }

    /// Before the frame is recorded. `video` is what an ordinary video would be drawn with.
    pub(crate) fn prepare(
        &mut self,
        tools: &GlowTools,
        surface: &PaintSurface,
        frame: &VideoFrame,
        look: &SphereLook,
        video: wgpu::BindGroup,
    ) -> WrappedVideo {
        let place = surface.bounds.size;
        let aspect = place.width.0.max(1.0) / place.height.0.max(1.0);
        let params = self.next_params(tools).clone();
        tools.queue.write_buffer(&params, 0, SphereParams::new(look, frame, aspect).as_bytes());
        WrappedVideo { video, sphere: self.group(tools, &params), mesh: self.mesh(tools, look) }
    }

    fn next_params(&mut self, tools: &GlowTools) -> &wgpu::Buffer {
        if self.used == self.params.len() {
            self.params.push(uniform(tools.device, "sphere_params", size_of::<SphereParams>()));
        }
        self.used += 1;
        &self.params[self.used - 1]
    }

    fn group(&self, tools: &GlowTools, params: &wgpu::Buffer) -> wgpu::BindGroup {
        tools.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("sphere_bind_group"),
            layout: &self.layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: params.as_entire_binding() }],
        })
    }

    fn mesh(&mut self, tools: &GlowTools, look: &SphereLook) -> Option<MeshBuffers> {
        let SphereSurface::Mesh { corners, indices } = &look.surface else { return None };
        if self.mesh.as_ref().is_none_or(|mesh| !Arc::ptr_eq(&mesh.made_of, corners)) {
            let buffer = |label, contents, usage| {
                let description = wgpu::util::BufferInitDescriptor { label: Some(label), contents, usage };
                tools.device.create_buffer_init(&description)
            };
            self.mesh = Some(MeshBuffers {
                made_of: corners.clone(),
                corners: buffer("sphere_corners", cast_slice(corners), wgpu::BufferUsages::VERTEX),
                indices: buffer("sphere_indices", cast_slice(indices), wgpu::BufferUsages::INDEX),
                count: indices.len() as u32,
            });
        }
        self.mesh.clone()
    }

    /// Into the window.
    pub(crate) fn draw(&self, wrapped: &WrappedVideo, pass: &mut wgpu::RenderPass<'_>) {
        self.window.draw(wrapped, pass);
    }

    /// Copies what shows into small textures for the light around it. `views` are the frame's luma and
    /// chroma, and what stands for bars. Returns the luma and the chroma of the copy.
    pub(crate) fn copy(
        &mut self,
        tools: &GlowTools,
        look: &SphereLook,
        frame: &VideoFrame,
        aspect: f32,
        views: [&TextureView; 3],
    ) -> [TextureView; 2] {
        // Whoever only shows the light needs the pipelines in the next frame too.
        self.next_params(tools);
        let size = sphere_copy_size(aspect);
        let mut copy = self.copy.take().filter(|copy| copy.size == size).unwrap_or_else(|| {
            let [luma, chroma] = COPY_FORMATS.map(|format| target(tools.device, "sphere_copy", size, format).view);
            ViewCopy { size, luma, chroma, of: None }
        });
        let of = Some((frame.id, look.view));
        if copy.of != of {
            // The shaders count in pixels of the window, so the whole window stands for the whole copy.
            let window = [0.0, 0.0, tools.viewport[0], tools.viewport[1]];
            let video = VideoParams {
                bounds: window,
                content_mask: window,
                corner_radii: [0.0; 4],
                rows: [[0.0; 4]; 3],
                hdr: [[0.0; 4]; 3],
                options: [0.0; 4],
            };
            tools.queue.write_buffer(&self.copy_video, 0, video.as_bytes());
            tools.queue.write_buffer(&self.copy_params, 0, SphereParams::new(look, frame, aspect).as_bytes());
            let wrapped = WrappedVideo {
                video: video_group(tools.device, tools.videos_layout, tools.sampler, &self.copy_video, views),
                sphere: self.group(tools, &self.copy_params),
                mesh: self.mesh(tools, look),
            };
            let mut encoder = tools
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("sphere_encoder") });
            let onto = |view| {
                let ops =
                    wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store };
                Some(wgpu::RenderPassColorAttachment { view, resolve_target: None, ops, depth_slice: None })
            };
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("sphere_pass"),
                color_attachments: &[onto(&copy.luma), onto(&copy.chroma)],
                ..Default::default()
            });
            pass.set_bind_group(0, tools.globals, &[]);
            self.small.draw(&wrapped, &mut pass);
            drop(pass);
            tools.queue.submit([encoder.finish()]);
            copy.of = of;
        }
        let copy = self.copy.insert(copy);
        [copy.luma.clone(), copy.chroma.clone()]
    }
}

fn wrapping(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    module: &wgpu::ShaderModule,
    [globe, mesh]: [&str; 2],
    targets: &[Option<wgpu::ColorTargetState>],
    depth: Option<TextureFormat>,
) -> Wrapping {
    let corner = [Some(wgpu::VertexBufferLayout {
        array_stride: size_of::<[f32; 5]>() as u64,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x2],
    })];
    let pipeline = |fragment: &str, is_mesh: bool| {
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(fragment),
            layout: Some(layout),
            vertex: wgpu::VertexState {
                module,
                entry_point: Some(if is_mesh { "vs_mesh" } else { "vs_video" }),
                buffers: if is_mesh { &corner } else { &[] },
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module,
                entry_point: Some(fragment),
                targets,
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: if is_mesh {
                    wgpu::PrimitiveTopology::TriangleList
                } else {
                    wgpu::PrimitiveTopology::TriangleStrip
                },
                ..wgpu::PrimitiveState::default()
            },
            depth_stencil: depth.map(|format| wgpu::DepthStencilState {
                format,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::Greater),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        })
    };
    Wrapping { globe: pipeline(globe, false), mesh: pipeline(mesh, true) }
}

fn onto_window(tools: &GlowTools, layout: &wgpu::PipelineLayout, module: &wgpu::ShaderModule) -> Wrapping {
    let window = [Some(wgpu::ColorTargetState {
        format: tools.target_format,
        blend: Some(tools.blend),
        write_mask: wgpu::ColorWrites::ALL,
    })];
    wrapping(tools.device, layout, module, ["fs_globe", "fs_mesh"], &window, Some(tools.depth_format))
}

impl Wrapping {
    // A mesh goes onto black, because it can leave places out.
    fn draw(&self, wrapped: &WrappedVideo, pass: &mut wgpu::RenderPass<'_>) {
        pass.set_pipeline(&self.globe);
        pass.set_bind_group(1, &wrapped.video, &[]);
        pass.set_bind_group(2, &wrapped.sphere, &[]);
        pass.draw(0..4, 0..1);
        if let Some(mesh) = &wrapped.mesh {
            pass.set_pipeline(&self.mesh);
            pass.set_vertex_buffer(0, mesh.corners.slice(..));
            pass.set_index_buffer(mesh.indices.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..mesh.count, 0, 0..1);
        }
    }
}
