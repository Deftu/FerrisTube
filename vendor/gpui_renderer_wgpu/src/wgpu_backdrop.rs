// Written for FerrisTube. See PATCHES.md.
use gpui::{Hsla, Rgba};

const BLEND: wgpu::BlendComponent = wgpu::BlendComponent {
    src_factor: wgpu::BlendFactor::Constant,
    dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
    operation: wgpu::BlendOperation::Add,
};

/// The backdrop as it is in the target. One that can't be seen through gets its color only.
pub(crate) fn in_target(backdrop: Hsla, premultiplied_alpha: bool) -> [f32; 4] {
    let Rgba { r, g, b, a } = backdrop.into();
    if premultiplied_alpha {
        [r * a, g * a, b * a, a]
    } else {
        [r, g, b, 1.0]
    }
}

pub(crate) fn color([r, g, b, a]: [f32; 4]) -> wgpu::Color {
    wgpu::Color {
        r: r.into(),
        g: g.into(),
        b: b.into(),
        a: a.into(),
    }
}

/// Puts the backdrop, which is the blend constant, in the place of what is there already. A usual
/// pipeline can only lay it over that, and both would show then.
pub(crate) struct BackdropPipelines {
    pub(crate) quads: wgpu::RenderPipeline,
    pub(crate) shadows: wgpu::RenderPipeline,
}

impl BackdropPipelines {
    pub(crate) fn new(
        device: &wgpu::Device,
        [globals, instances]: [&wgpu::BindGroupLayout; 2],
        shader: &str,
        format: wgpu::TextureFormat,
        depth_format: wgpu::TextureFormat,
    ) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("backdrop"),
            source: wgpu::ShaderSource::Wgsl(shader.into()),
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("backdrop_pipeline_layout"),
            bind_group_layouts: &[Some(globals), Some(instances)],
            immediate_size: 0,
        });
        let pipeline = |name, vertex, fragment| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(name),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some(vertex),
                    buffers: &[],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(fragment),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: Some(wgpu::BlendState {
                            color: BLEND,
                            alpha: BLEND,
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
                    depth_compare: Some(wgpu::CompareFunction::Greater),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        Self {
            quads: pipeline("backdrop_quads", "vs_quad", "fs_quad_backdrop"),
            shadows: pipeline("backdrop_shadows", "vs_shadow", "fs_shadow_backdrop"),
        }
    }
}
