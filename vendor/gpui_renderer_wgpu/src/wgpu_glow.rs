// Written for FerrisTube. See PATCHES.md.
use std::{
    any::Any,
    mem::{replace, take},
    num::NonZeroU64,
    sync::Arc,
    time::{Duration, Instant},
};

use bytemuck::{Pod, Zeroable, bytes_of};
use gpui::{PaintSurface, SphereLook, SphereView, VideoFilter, VideoFrame, VideoParams};
use parking_lot::Mutex;
use wgpu::{BlendComponent, BlendFactor, BlendOperation, BlendState, TextureFormat, TextureUsages, TextureView};

use crate::wgpu_drawn::DrawnFormats;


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

    /// Keeps what the current frame needs alive, in place of the frame before it.
    pub fn hold(&self, keepalive: Arc<dyn Any + Send + Sync>) {
        *self.frame.lock() = Some(keepalive);
    }

    /// Follows what shows of a video that goes all around the person. `aspect` is the one of its place.
    pub fn look_into(&self, look: SphereLook, aspect: f32) {
        *self.sphere.lock() = Some((look, aspect));
    }

    pub(crate) fn sphere(&self) -> Option<(SphereLook, f32)> {
        self.sphere.lock().clone()
    }

    pub(crate) fn held(&self) -> Option<Arc<dyn Any + Send + Sync>> {
        self.frame.lock().clone()
    }

}

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
struct GlowParams {
    bounds: [f32; 4],
    mask: [f32; 4],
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

/// What a light and a sphere are drawn with, beside their own things.
pub(crate) struct GlowTools<'a> {
    pub(crate) device: &'a wgpu::Device,
    pub(crate) queue: &'a wgpu::Queue,
    pub(crate) globals: &'a wgpu::BindGroup,
    pub(crate) globals_layout: &'a wgpu::BindGroupLayout,
    pub(crate) videos_layout: &'a wgpu::BindGroupLayout,
    pub(crate) sampler: &'a wgpu::Sampler,
    pub(crate) glow_shader: &'static str,
    pub(crate) sphere_shader: &'static str,
    pub(crate) target_format: TextureFormat,
    pub(crate) blend: BlendState,
    pub(crate) depth_format: TextureFormat,
    pub(crate) drawn_formats: DrawnFormats,
    // The window's size in pixels.
    pub(crate) viewport: [f32; 2],
    // How many times as bright as white the window gets. 1 in SDR.
    pub(crate) headroom: f32,
}

pub(crate) struct Target {
    pub(crate) view: TextureView,
}

/// The picture that a light is made of.
pub(crate) struct GlowSource<'a> {
    pub(crate) luma: &'a TextureView,
    pub(crate) chroma: &'a TextureView,
    pub(crate) no_bars: &'a TextureView,
    pub(crate) aspect: f32,
    // Nothing for an ordinary video.
    pub(crate) view: Option<SphereView>,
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

struct Pass {
    params: wgpu::Buffer,
    group: wgpu::BindGroup,
}

pub(crate) struct GlowPipeline {
    target_format: TextureFormat,
    // Nothing where they can't be found.
    find_bars: Option<wgpu::RenderPipeline>,
    spread: wgpu::RenderPipeline,
    blur: wgpu::RenderPipeline,
    mix: wgpu::RenderPipeline,
    light: wgpu::RenderPipeline,
    // The same for the other one of SDR and HDR, once the window has changed between them.
    other_light: Option<wgpu::RenderPipeline>,
    module: wgpu::ShaderModule,
    pipeline_layout: wgpu::PipelineLayout,
    // Of the bars, the spread, both directions of the blur, and the light.
    passes: [Pass; 5],
    video: wgpu::Buffer,
    targets: Option<Targets>,
    bars: Option<Bars>,
    last: Option<(u64, GlowLook, Option<VideoFilter>, Option<SphereView>)>,
    // While the last frame can't be written to again, the same id means the same picture.
    held: Option<Arc<dyn Any + Send + Sync>>,
    has_picture: bool,
    changed_at: Instant,
    drawn_at: Instant,
    is_used: bool,
}

impl GlowPipeline {
    pub(crate) fn new(tools: &GlowTools) -> Self {
        let device = tools.device;
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("glow_shaders"),
            source: wgpu::ShaderSource::Wgsl(tools.glow_shader.into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("glow_layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: NonZeroU64::new(size_of::<GlowParams>() as u64),
                },
                count: None,
            }],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("glow_pipeline_layout"),
            bind_group_layouts: &[Some(tools.globals_layout), Some(tools.videos_layout), Some(&layout)],
            immediate_size: 0,
        });
        let cover = |name, fragment, format, blend| {
            pipeline(device, &pipeline_layout, &module, [name, "vs_glow_cover", fragment], format, blend, None)
        };
        let pass = |name| {
            let params = uniform(device, name, size_of::<GlowParams>());
            let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(name),
                layout: &layout,
                entries: &[wgpu::BindGroupEntry { binding: 0, resource: params.as_entire_binding() }],
            });
            Pass { params, group }
        };
        let now = Instant::now();
        let DrawnFormats { light: light_format, bars: bars_format, .. } = tools.drawn_formats;
        Self {
            target_format: tools.target_format,
            find_bars: bars_format.map(|format| cover("glow_bars", "fs_glow_bars", format, None)),
            spread: cover("glow_spread", "fs_glow_spread", light_format, None),
            blur: cover("glow_blur", "fs_glow_blur", light_format, None),
            mix: cover(
                "glow_mix",
                "fs_glow_blur",
                light_format,
                Some(blend(BlendFactor::Constant, BlendFactor::OneMinusConstant)),
            ),
            light: light(tools, &pipeline_layout, &module),
            other_light: None,
            module,
            pipeline_layout,
            passes: ["glow_bars", "glow_spread", "glow_across", "glow_down", "glow"].map(pass),
            video: uniform(device, "glow_video", size_of::<VideoParams>()),
            targets: None,
            bars: None,
            last: None,
            held: None,
            has_picture: false,
            changed_at: now,
            drawn_at: now,
            is_used: false,
        }
    }

    /// Before each frame, because the window can change between SDR and HDR. The light goes on as it is.
    pub(crate) fn follow(&mut self, tools: &GlowTools) {
        if self.target_format != tools.target_format {
            let next = self.other_light.take();
            let next = next.unwrap_or_else(|| light(tools, &self.pipeline_layout, &self.module));
            self.other_light = Some(replace(&mut self.light, next));
            self.target_format = tools.target_format;
        }
    }

    /// Whether it was drawn since the last call.
    pub(crate) fn take_used(&mut self) -> bool {
        take(&mut self.is_used)
    }

    /// The bars that the light covers in this scene.
    pub(crate) fn bars(&self) -> Option<&TextureView> {
        Some(self.bars.as_ref().filter(|_| self.is_used && self.has_picture)?.view())
    }

    /// Before the frame is recorded. Gives what the light is then drawn with. `frame` is the
    /// video's own.
    pub(crate) fn prepare(
        &mut self,
        tools: &GlowTools,
        surface: &PaintSurface,
        frame: &VideoFrame,
        glow: &VideoGlow,
        picture: &GlowSource,
    ) -> wgpu::BindGroup {
        self.is_used = true;
        let look = glow.look;
        let margin = look.margin();
        let aspect = picture.aspect;
        let area = [aspect / 2.0 + margin, 0.5 + margin];
        let texel =
            (look.blur / BLUR_TEXELS).max(1.0 / MAX_ROWS).max(2.0 * area[0].max(area[1]) / MAX_SIDE);
        let size = area.map(|half| (2.0 * half / texel).ceil().max(1.0) as u32);
        if self.targets.as_ref().is_none_or(|targets| targets.size != size) {
            self.targets = None;
            self.has_picture = false;
            self.last = None;
        }
        let targets = self.targets.get_or_insert_with(|| Targets::new(tools.device, size, tools.drawn_formats.light));
        let bars_format = tools.drawn_formats.bars.filter(|_| look.covers_bars);
        if bars_format.is_some() != self.bars.is_some() {
            self.bars = bars_format.map(|format| Bars::new(tools.device, format));
        }

        let now = Instant::now();
        let seconds = now.duration_since(self.drawn_at).as_secs_f32().min(LONGEST_STEP);
        let now_shown = Some((frame.id, look, frame.filter, picture.view));
        let is_new = self.last != now_shown;
        let is_fading = self.has_picture && now.duration_since(self.changed_at) < look.settle_time();
        let video = VideoParams::new(surface, frame);
        let params = GlowParams {
            bounds: video.bounds,
            mask: video.content_mask,
            rows: video.rows,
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
            has_bars: if self.bars.is_some() { 1.0 } else { 0.0 },
            opacity: glow.opacity,
            pad: [0.0; 3],
        };
        let &GlowSource { luma, chroma, no_bars, .. } = picture;
        let source = |views: [&TextureView; 3]| source_group(tools, &self.video, views);
        let [bars_pass, spread_pass, across_pass, down_pass, light_pass] = &self.passes;
        let write = |pass: &Pass, params: GlowParams| tools.queue.write_buffer(&pass.params, 0, bytes_of(&params));
        write(light_pass, params);

        if is_new || is_fading {
            let mut encoder = tools
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("glow_encoder") });
            let mut cover = |pipeline, target: &Target, source: &wgpu::BindGroup, pass: &Pass, share: f32| {
                let load = wgpu::LoadOp::Load;
                let mut encoded = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("glow_pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &target.view,
                        resolve_target: None,
                        ops: wgpu::Operations { load, store: wgpu::StoreOp::Store },
                        depth_slice: None,
                    })],
                    ..Default::default()
                });
                let share = f64::from(share);
                encoded.set_blend_constant(wgpu::Color { r: share, g: share, b: share, a: share });
                encoded.set_pipeline(pipeline);
                encoded.set_bind_group(0, tools.globals, &[]);
                encoded.set_bind_group(1, source, &[]);
                encoded.set_bind_group(2, &pass.group, &[]);
                encoded.draw(0..3, 0..1);
            };
            let [across, down] = params.blur_step;
            if is_new {
                tools.queue.write_buffer(&self.video, 0, video.as_bytes());
                if let (Some(bars), Some(find_bars)) = (&mut self.bars, &self.find_bars) {
                    // A filter can make black bars grey, and they have to be found anyway.
                    write(bars_pass, GlowParams { rows: frame.rgb_rows(), ..params });
                    let source = source([luma, chroma, bars.view()]);
                    bars.current = 1 - bars.current;
                    cover(find_bars, &bars.targets[bars.current], &source, bars_pass, 1.0);
                }
                write(spread_pass, params);
                let whole = source([luma, chroma, self.bars.as_ref().map_or(no_bars, Bars::view)]);
                cover(&self.spread, &targets.spread, &whole, spread_pass, 1.0);
                let blur_sigma = look.blur / (2.0 * area[0] * across);
                write(across_pass, GlowParams { blur_step: [across, 0.0], blur_sigma, ..params });
                let spread = source([&targets.spread.view, &targets.spread.view, no_bars]);
                cover(&self.blur, &targets.blurred_across, &spread, across_pass, 1.0);
            }
            let share = if self.has_picture && !look.fade.is_zero() {
                1.0 - (-3.0 * seconds / look.fade.as_secs_f32()).exp()
            } else {
                1.0
            };
            let blur_sigma = look.blur / (2.0 * area[1] * down);
            write(down_pass, GlowParams { blur_step: [0.0, down], blur_sigma, ..params });
            let blurred = source([&targets.blurred_across.view, &targets.blurred_across.view, no_bars]);
            cover(&self.mix, &targets.shown, &blurred, down_pass, share);
            // The buffers are written again for another light in the same frame.
            tools.queue.submit([encoder.finish()]);
            self.has_picture = true;
            self.drawn_at = now;
            if is_new {
                self.changed_at = now;
                self.last = now_shown;
                self.held = glow.held();
            }
        }
        source([&targets.shown.view, &targets.shown.view, no_bars])
    }

    /// Into the window.
    pub(crate) fn draw(&self, light: &wgpu::BindGroup, pass: &mut wgpu::RenderPass<'_>) {
        let [.., own] = &self.passes;
        pass.set_pipeline(&self.light);
        pass.set_bind_group(1, light, &[]);
        pass.set_bind_group(2, &own.group, &[]);
        pass.draw(0..4, 0..1);
    }
}

fn pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    module: &wgpu::ShaderModule,
    [name, vertex, fragment]: [&str; 3],
    format: TextureFormat,
    blend: Option<BlendState>,
    depth: Option<TextureFormat>,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(name),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module,
            entry_point: Some(vertex),
            buffers: &[],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module,
            entry_point: Some(fragment),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend,
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleStrip,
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
}

fn light(tools: &GlowTools, layout: &wgpu::PipelineLayout, module: &wgpu::ShaderModule) -> wgpu::RenderPipeline {
    let blend = blend(BlendFactor::One, BlendFactor::OneMinusSrcAlpha);
    let names = ["glow", "vs_glow", "fs_glow"];
    pipeline(tools.device, layout, module, names, tools.target_format, Some(blend), Some(tools.depth_format))
}

/// Luma or a color, chroma, and the bars.
fn source_group(tools: &GlowTools, video: &wgpu::Buffer, views: [&TextureView; 3]) -> wgpu::BindGroup {
    video_group(tools.device, tools.videos_layout, tools.sampler, video, views)
}

/// What the shader of a video takes, which is also the source of each step here.
pub(crate) fn video_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    sampler: &wgpu::Sampler,
    params: &wgpu::Buffer,
    [luma, chroma, bars]: [&TextureView; 3],
) -> wgpu::BindGroup {
    let entry = |binding, resource| wgpu::BindGroupEntry { binding, resource };
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("video_bind_group"),
        layout,
        entries: &[
            entry(0, params.as_entire_binding()),
            entry(1, wgpu::BindingResource::TextureView(luma)),
            entry(2, wgpu::BindingResource::TextureView(chroma)),
            entry(3, wgpu::BindingResource::Sampler(sampler)),
            entry(4, wgpu::BindingResource::TextureView(bars)),
        ],
    })
}

/// Stands for the bars of a video whose bars nobody looks for. Every video needs it, so it asks for nothing that a
/// device could lack.
pub(crate) fn no_bars(device: &wgpu::Device) -> TextureView {
    texture(device, "no_bars", [2, 1], TextureFormat::Rgba8Unorm, TextureUsages::TEXTURE_BINDING)
}

pub(crate) fn uniform(device: &wgpu::Device, label: &str, size: usize) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size: size as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

fn blend(src_factor: BlendFactor, dst_factor: BlendFactor) -> BlendState {
    let both = BlendComponent { src_factor, dst_factor, operation: BlendOperation::Add };
    BlendState { color: both, alpha: both }
}

// All zeros until something is drawn into it.
pub(crate) fn target(device: &wgpu::Device, label: &str, size: [u32; 2], format: TextureFormat) -> Target {
    let usage = TextureUsages::TEXTURE_BINDING | TextureUsages::RENDER_ATTACHMENT;
    Target { view: texture(device, label, size, format, usage) }
}

fn texture(
    device: &wgpu::Device,
    label: &str,
    [width, height]: [u32; 2],
    format: TextureFormat,
    usage: TextureUsages,
) -> TextureView {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    texture.create_view(&wgpu::TextureViewDescriptor::default())
}

impl Targets {
    fn new(device: &wgpu::Device, size: [u32; 2], format: TextureFormat) -> Self {
        let light = |label| target(device, label, size, format);
        Self {
            size,
            spread: light("glow_spread"),
            blurred_across: light("glow_blurred_across"),
            shown: light("glow_shown"),
        }
    }
}

impl Bars {
    fn new(device: &wgpu::Device, format: TextureFormat) -> Self {
        let bars = || target(device, "glow_bars", [2, 1], format);
        Self { targets: [bars(), bars()], current: 0 }
    }

    fn view(&self) -> &TextureView {
        &self.targets[self.current].view
    }
}
