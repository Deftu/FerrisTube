// Written for FerrisTube. See PATCHES.md.
use std::num::NonZeroU64;

const SHADER: &str = "
struct Corners {
    viewport: vec2<f32>,
    radius: f32,
    pad: f32,
}

@group(0) @binding(0) var<uniform> corners: Corners;

@vertex
fn vs_corner(@builtin(vertex_index) vertex: u32, @builtin(instance_index) corner: u32) -> @builtin(position) vec4<f32> {
    let unit = vec2<f32>(f32(vertex & 1u), f32(vertex >> 1u));
    let side = vec2<f32>(f32(corner & 1u), f32(corner >> 1u));
    let place = side * (corners.viewport - corners.radius) + unit * corners.radius;
    return vec4<f32>(place.x / corners.viewport.x * 2.0 - 1.0, 1.0 - place.y / corners.viewport.y * 2.0, 0.5, 1.0);
}

// The part of what is there already that stays.
@fragment
fn fs_corner(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let middle = clamp(position.xy, vec2<f32>(corners.radius), corners.viewport - corners.radius);
    let distance = length(position.xy - middle) - corners.radius;
    return vec4<f32>(clamp(0.5 - distance, 0.0, 1.0));
}
";

/// Cuts the corners off a finished frame, for a window that nobody else gives round ones.
pub(crate) struct WindowCorners {
    pipeline: wgpu::RenderPipeline,
    params: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
}

impl WindowCorners {
    pub(crate) fn new(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        depth_format: wgpu::TextureFormat,
        premultiplied_alpha: bool,
    ) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("window_corners"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("window_corners_layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: NonZeroU64::new(size_of::<[f32; 4]>() as u64),
                },
                count: None,
            }],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("window_corners_pipeline_layout"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let keep = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::Zero,
            dst_factor: wgpu::BlendFactor::SrcAlpha,
            operation: wgpu::BlendOperation::Add,
        };
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("window_corners"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_corner"),
                buffers: &[],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_corner"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState {
                        color: if premultiplied_alpha { keep } else { KEEP_COLOR },
                        alpha: keep,
                    }),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                ..wgpu::PrimitiveState::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: depth_format,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::Always),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        let params = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("window_corners_params"),
            size: size_of::<[f32; 4]>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("window_corners_bind_group"),
            layout: &layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: params.as_entire_binding() }],
        });
        Self { pipeline, params, bind_group }
    }

    /// Before the frame is submitted. `radius` is in pixels.
    pub(crate) fn prepare(&self, queue: &wgpu::Queue, (width, height): (f32, f32), radius: f32) {
        let radius = radius.min(width / 2.0).min(height / 2.0);
        queue.write_buffer(&self.params, 0, bytemuck::bytes_of(&[width, height, radius, 0.0]));
    }

    /// After everything else. Takes the first bind group.
    pub(crate) fn draw(&self, pass: &mut wgpu::RenderPass<'_>) {
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bind_group, &[]);
        pass.draw(0..4, 0..4);
    }
}

// Straight alpha: the window's own colors stay what they are.
const KEEP_COLOR: wgpu::BlendComponent = wgpu::BlendComponent {
    src_factor: wgpu::BlendFactor::Zero,
    dst_factor: wgpu::BlendFactor::One,
    operation: wgpu::BlendOperation::Add,
};
