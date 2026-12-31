// Written for FerrisTube. See PATCHES.md.
use std::num::NonZeroU64;

use bytemuck::{Pod, Zeroable, bytes_of};
use gpui::{Bounds, DevicePixels, PaintSurface, ScaledPixels, Size, point, size};
use wgpu::{TextureFormat, TextureUsages, TextureView};

use crate::wgpu_glow::{GlowTools, uniform};

const SHADER: &str = "
struct Blur {
    viewport: vec2<f32>,
    // Of the part of the window that was drawn again, and how large it is.
    origin: vec2<f32>,
    size: vec2<f32>,
    // Of the small picture, in texels of its own.
    small: vec2<f32>,
    // Left, top, right and bottom of what is covered.
    covers: vec4<f32>,
    // In texels of the small picture.
    sigma: f32,
}

@group(1) @binding(0) var<uniform> blur: Blur;
@group(1) @binding(1) var picture: texture_2d<f32>;
@group(1) @binding(2) var smooth_sampler: sampler;

const SHRINKS: f32 = 8.0;

@vertex
fn vs_whole(@builtin(vertex_index) vertex: u32) -> @builtin(position) vec4<f32> {
    let unit = vec2<f32>(f32(vertex & 1u), f32(vertex >> 1u));
    return vec4<f32>(unit * 2.0 - 1.0, 0.5, 1.0);
}

@vertex
fn vs_place(@builtin(vertex_index) vertex: u32) -> @builtin(position) vec4<f32> {
    let unit = vec2<f32>(f32(vertex & 1u), f32(vertex >> 1u));
    let place = mix(blur.covers.xy, blur.covers.zw, unit) / blur.viewport;
    return vec4<f32>(place.x * 2.0 - 1.0, 1.0 - place.y * 2.0, 0.5, 1.0);
}

// Each sample is the middle of four pixels, so sixteen of them are the whole square.
@fragment
fn fs_shrink(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    var sum = vec4<f32>(0.0);
    for (var row = 0; row < 4; row++) {
        for (var column = 0; column < 4; column++) {
            let pixel = position.xy * SHRINKS + vec2<f32>(f32(column), f32(row)) * 2.0 - 3.0;
            let inside = clamp(pixel, vec2<f32>(0.5), blur.size - 0.5);
            sum += textureSampleLevel(picture, smooth_sampler, inside / blur.size, 0.0);
        }
    }
    return sum / 16.0;
}

fn blurred(position: vec4<f32>, along: vec2<i32>) -> vec4<f32> {
    let at = vec2<i32>(position.xy);
    let last = vec2<i32>(blur.small) - 1;
    let reach = i32(ceil(blur.sigma * 2.5));
    var sum = vec4<f32>(0.0);
    var weights = 0.0;
    for (var step = -reach; step <= reach; step++) {
        let far = f32(step) / blur.sigma;
        let weight = exp(-0.5 * far * far);
        sum += textureLoad(picture, clamp(at + along * step, vec2<i32>(0), last), 0) * weight;
        weights += weight;
    }
    return sum / weights;
}

@fragment
fn fs_across(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    return blurred(position, vec2<i32>(1, 0));
}

@fragment
fn fs_down(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    return blurred(position, vec2<i32>(0, 1));
}

@fragment
fn fs_place(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let texel = (position.xy - blur.origin) / SHRINKS;
    return textureSampleLevel(picture, smooth_sampler, texel / blur.small, 0.0);
}
";

// The same as in the shader.
const SHRINKS: u32 = 8;
const LARGEST_SIGMA: f32 = 8.0;

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
struct BlurParams {
    viewport: [f32; 2],
    origin: [f32; 2],
    size: [f32; 2],
    small: [f32; 2],
    covers: [f32; 4],
    sigma: f32,
    pad: [f32; 3],
}

/// The part of the window that is drawn a second time, in pixels.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Region {
    pub(crate) origin: [u32; 2],
    pub(crate) size: [u32; 2],
}

impl Region {
    pub(crate) fn bounds(self) -> Bounds<ScaledPixels> {
        let [x, y] = self.origin.map(|side| ScaledPixels(side as f32));
        let [width, height] = self.size.map(|side| ScaledPixels(side as f32));
        Bounds { origin: point(x, y), size: size(width, height) }
    }
}

struct Targets {
    size: [u32; 2],
    whole: TextureView,
    depth: TextureView,
    small: [TextureView; 2],
    // What each step reads: the whole, and both small ones.
    groups: [wgpu::BindGroup; 3],
}

/// Shows what lies below one surface of a window, blurred. That part is drawn again into a picture of its own, since a
/// frame can't be read while it's drawn.
pub(crate) struct Blur {
    format: TextureFormat,
    shrink: wgpu::RenderPipeline,
    across: wgpu::RenderPipeline,
    down: wgpu::RenderPipeline,
    place: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    params: wgpu::Buffer,
    pub(crate) globals: wgpu::Buffer,
    pub(crate) globals_group: wgpu::BindGroup,
    targets: Option<Targets>,
}

/// The place of the surface that blurs, if there is one.
pub(crate) fn find(surfaces: &[PaintSurface]) -> Option<(usize, f32)> {
    let mut blurs = surfaces.iter().enumerate();
    blurs.find_map(|(index, surface)| Some((index, surface.video.source.blurs_below()?)))
}

impl Blur {
    /// `gamma` is the second entry of the window's own globals.
    pub(crate) fn new(tools: &GlowTools, globals_size: usize, gamma: wgpu::BufferBinding<'_>) -> Self {
        let device = tools.device;
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("blur"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let entry = |binding, visibility, ty| wgpu::BindGroupLayoutEntry { binding, visibility, ty, count: None };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("blur_layout"),
            entries: &[
                entry(
                    0,
                    wgpu::ShaderStages::VERTEX_FRAGMENT,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: NonZeroU64::new(size_of::<BlurParams>() as u64),
                    },
                ),
                entry(
                    1,
                    wgpu::ShaderStages::FRAGMENT,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
                entry(
                    2,
                    wgpu::ShaderStages::FRAGMENT,
                    wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                ),
            ],
        });
        // The first group stays the window's, for whatever is drawn after it.
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("blur_pipeline_layout"),
            bind_group_layouts: &[Some(tools.globals_layout), Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = |vertex, fragment, depth_format: Option<TextureFormat>| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(fragment),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some(vertex),
                    buffers: &[],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(fragment),
                    targets: &[Some(tools.target_format.into())],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleStrip,
                    ..wgpu::PrimitiveState::default()
                },
                depth_stencil: depth_format.map(|format| wgpu::DepthStencilState {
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
        let globals = uniform(device, "blur_globals", globals_size);
        let globals_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("blur_globals"),
            layout: tools.globals_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: globals.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Buffer(gamma) },
            ],
        });
        Self {
            format: tools.target_format,
            shrink: pipeline("vs_whole", "fs_shrink", None),
            across: pipeline("vs_whole", "fs_across", None),
            down: pipeline("vs_whole", "fs_down", None),
            place: pipeline("vs_place", "fs_place", Some(tools.depth_format)),
            params: uniform(device, "blur_params", size_of::<BlurParams>()),
            layout,
            globals,
            globals_group,
            targets: None,
        }
    }

    /// While nothing blurs. The pipelines stay, as making them takes longer than a frame.
    pub(crate) fn rest(&mut self) {
        self.targets = None;
    }

    pub(crate) fn fits(&self, tools: &GlowTools) -> bool {
        self.format == tools.target_format
    }

    /// Before the frame is recorded. Nothing if none of it is in the window.
    pub(crate) fn prepare(
        &mut self,
        tools: &GlowTools,
        surface: &PaintSurface,
        sigma: f32,
        window: Size<DevicePixels>,
    ) -> Option<Region> {
        let covers = surface.bounds.intersect(&surface.content_mask.bounds);
        let window = [window.width.0.max(0) as u32, window.height.0.max(0) as u32];
        let corner = covers.bottom_right();
        // Whole pixels, with what the blur brings in from beside it.
        let beside = 2.0 * sigma;
        let from = [covers.origin.x.0, covers.origin.y.0].map(|from| (from - beside).max(0.0) as u32);
        let to = [corner.x.0, corner.y.0].map(|to| (to + beside).ceil().max(0.0) as u32);
        let to = [to[0].min(window[0]), to[1].min(window[1])];
        if covers.is_empty() || from[0] >= to[0] || from[1] >= to[1] {
            return None;
        }
        let size = [to[0] - from[0], to[1] - from[1]];
        if self.targets.as_ref().is_none_or(|targets| targets.size != size) {
            self.targets = Some(self.make_targets(tools, size));
        }
        let params = BlurParams {
            viewport: window.map(|side| side as f32),
            origin: from.map(|side| side as f32),
            size: size.map(|side| side as f32),
            small: shrunk(size).map(|side| side as f32),
            covers: [covers.origin.x.0, covers.origin.y.0, corner.x.0, corner.y.0],
            sigma: (sigma / SHRINKS as f32).clamp(0.5, LARGEST_SIGMA),
            pad: [0.0; 3],
        };
        tools.queue.write_buffer(&self.params, 0, bytes_of(&params));
        Some(Region { origin: from, size })
    }

    fn make_targets(&self, tools: &GlowTools, size: [u32; 2]) -> Targets {
        let device = tools.device;
        let target = |label, [width, height]: [u32; 2], format, usage| {
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: usage | TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
                texture_binding_view_dimension: None,
            });
            texture.create_view(&wgpu::TextureViewDescriptor::default())
        };
        let read = TextureUsages::TEXTURE_BINDING;
        let whole = target("blur_whole", size, self.format, read);
        let small = ["blur_one", "blur_other"].map(|label| target(label, shrunk(size), self.format, read));
        let group = |view| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("blur"),
                layout: &self.layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: self.params.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(view) },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(tools.sampler) },
                ],
            })
        };
        Targets {
            size,
            depth: target("blur_depth", size, tools.depth_format, TextureUsages::empty()),
            groups: [group(&whole), group(&small[0]), group(&small[1])],
            whole,
            small,
        }
    }

    /// Where the part is drawn again: the picture, then its depth.
    pub(crate) fn whole(&self) -> Option<(&TextureView, &TextureView)> {
        self.targets.as_ref().map(|targets| (&targets.whole, &targets.depth))
    }

    /// Once that is done.
    pub(crate) fn blur(&self, encoder: &mut wgpu::CommandEncoder) {
        let Some(Targets { small: [one, other], groups: [whole, from_one, from_other], .. }) = &self.targets else {
            return;
        };
        let steps = [(&self.shrink, whole, one), (&self.across, from_one, other), (&self.down, from_other, one)];
        for (pipeline, from, to) in steps {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("blur"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: to,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                    depth_slice: None,
                })],
                ..Default::default()
            });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &self.globals_group, &[]);
            pass.set_bind_group(1, from, &[]);
            pass.draw(0..4, 0..1);
        }
    }

    pub(crate) fn draw(&self, pass: &mut wgpu::RenderPass<'_>) {
        if let Some(targets) = &self.targets {
            pass.set_pipeline(&self.place);
            pass.set_bind_group(1, &targets.groups[1], &[]);
            pass.draw(0..4, 0..1);
        }
    }
}

fn shrunk(size: [u32; 2]) -> [u32; 2] {
    size.map(|side| side.div_ceil(SHRINKS))
}
