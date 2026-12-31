// Written for FerrisTube. See PATCHES.md.
#[cfg(target_os = "android")]
use anyhow::bail;
use anyhow::{Context as _, Result, ensure};
use gpui::{
    HdrParams, PaintSurface, SphereVideo, VideoFrame, VideoParams, VideoPicture, VideoPlanes,
    VideoTransfer,
};
use std::{any::Any, sync::Arc};

#[cfg(target_os = "linux")]
use crate::wgpu_dma_buf::DmaBufs;
use crate::wgpu_glow::{GlowPipeline, GlowSource, GlowTools, VideoGlow, no_bars, video_group};
#[cfg(target_os = "android")]
use crate::{wgpu_hardware_buffer::{HardwareBuffers, scale}, wgpu_read_back::read_back};
use crate::wgpu_sphere::{SpherePipeline, WrappedVideo};

/// The textures of the videos on screen, and what their draws need.
#[derive(Default)]
pub(crate) struct Videos {
    textures: Vec<VideoTextures>,
    // One for each draw of a frame, kept for the next frame.
    params: Vec<wgpu::Buffer>,
    draws: Vec<Option<Draw>>,
    // Only while a light shows.
    glow: Option<GlowPipeline>,
    // Only while a video shows that goes all around the person.
    sphere: Option<SpherePipeline>,
    no_bars: Option<wgpu::TextureView>,
    has_hdr: bool,
    without: Without,
    // The most that was ever left out, which was logged by then.
    logged: Without,
    // Frames with a video on this device.
    frame_count: u32,
    #[cfg(target_os = "linux")]
    dma_bufs: DmaBufs,
    #[cfg(target_os = "android")]
    hardware_buffers: HardwareBuffers,
}

/// What videos do without because the driver refused a frame with it. Each step includes those above it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Without {
    #[default]
    Nothing,
    /// Pictures that stay where the decoder put them. They're copied instead.
    LentPictures,
    /// Textures with 16 bits, and the light.
    Extras,
    /// The videos themselves, so that at least the rest of the window shows.
    Videos,
}

// A device that is lost within this many frames with a video was probably lost because of it.
const FIRST_FRAMES: u32 = 600;

struct VideoTextures {
    id: u64,
    format: PlaneFormat,
    luma: wgpu::Texture,
    chroma: wgpu::Texture,
    luma_view: wgpu::TextureView,
    chroma_view: wgpu::TextureView,
    is_used: bool,
    // The picture that the textures belong to, if they aren't the renderer's own.
    lent: Option<Arc<dyn Any + Send + Sync>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct PlaneFormat {
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) ten_bit: bool,
}

enum Draw {
    Video(wgpu::BindGroup),
    // The light around one.
    Glow(wgpu::BindGroup),
    Sphere(WrappedVideo),
}

impl Videos {
    /// Before a frame is recorded: asks each video for its picture and uploads the new ones.
    pub(crate) fn prepare(&mut self, tools: &GlowTools, surfaces: &[PaintSurface]) {
        let queue = tools.queue;
        self.draws.clear();
        if self.glow.as_mut().is_some_and(|glow| !glow.take_used()) {
            self.glow = None;
        }
        if let Some(glow) = &mut self.glow {
            glow.follow(tools);
        }
        if self.sphere.as_mut().is_some_and(|sphere| !sphere.begin(tools)) {
            self.sphere = None;
        }
        if surfaces.is_empty() {
            self.textures.drain(..).for_each(|textures| textures.give_back(queue));
            self.params.clear();
            self.has_hdr = false;
            // The next video may be one that works.
            self.without = self.without.min(Without::Extras);
            return;
        }
        for textures in &mut self.textures {
            textures.is_used = false;
        }
        #[cfg(target_os = "linux")]
        let adapter = self.dma_bufs.adapter(tools.device);
        #[cfg(not(target_os = "linux"))]
        let adapter = 0;
        let (mut has_hdr, mut has_gap) = (false, false);
        for (index, surface) in surfaces.iter().enumerate() {
            if surface.video.source.blurs_below().is_some() {
                self.draws.push(None);
                continue;
            }
            let frame = surface.video.source.frame(adapter);
            has_gap |= frame.is_none();
            let draw = frame.filter(|frame| self.shows(frame)).and_then(|frame| {
                has_hdr |= frame.transfer != VideoTransfer::Sdr;
                // A frame that can't be shown must not take the rest of the window with it.
                self.prepare_one(tools, index, surface, frame)
                    .inspect_err(|error| log::error!("drawing a video frame: {error:#}"))
                    .ok()
            });
            self.draws.push(draw);
        }
        // A video has no picture for a moment while it seeks or changes its quality. The display would change its
        // brightness twice for that.
        self.has_hdr = has_hdr || (self.has_hdr && has_gap);
        for textures in self.textures.extract_if(.., |textures| !textures.is_used) {
            textures.give_back(queue);
        }
        self.params.truncate(surfaces.len());
        if self.draws.iter().any(Option::is_some) {
            self.frame_count = self.frame_count.saturating_add(1);
        }
    }

    fn shows(&self, frame: &VideoFrame) -> bool {
        match self.without {
            Without::Nothing | Without::LentPictures => true,
            Without::Extras => !frame.keepalive.is::<VideoGlow>(),
            Without::Videos => false,
        }
    }

    /// After the driver refused a frame. Whether it had videos that can be drawn in a simpler way, or left out.
    pub(crate) fn simplify(&mut self, queue: &wgpu::Queue, error: &str) -> bool {
        if self.draws.is_empty() {
            return false;
        }
        if self.without == Without::Videos {
            // It fails without them too, so they aren't the reason.
            self.without = Without::Nothing;
            return false;
        }
        self.without = self.simpler();
        if self.without > self.logged {
            self.logged = self.without;
            log::error!("a frame with a video failed, videos go on without {:?}: {error}", self.without);
        }
        self.textures.drain(..).for_each(|textures| textures.give_back(queue));
        self.params.clear();
        (self.glow, self.sphere, self.no_bars) = (None, None, None);
        true
    }

    /// What the next device should do without, after this one was lost.
    pub(crate) fn after_loss(&self) -> Without {
        if (1..=FIRST_FRAMES).contains(&self.frame_count) { self.simpler() } else { self.without }
    }

    /// On a new device.
    pub(crate) fn start_without(&mut self, without: Without) {
        if without > Without::Nothing {
            log::warn!("videos go on without {without:?}");
        }
        (self.without, self.logged) = (without, without);
    }

    fn simpler(&self) -> Without {
        match self.without {
            Without::Nothing if self.textures.iter().any(|textures| textures.lent.is_some()) => Without::LentPictures,
            Without::Nothing | Without::LentPictures => Without::Extras,
            Without::Extras | Without::Videos => Without::Videos,
        }
    }

    /// Whether the last frame had an HDR video.
    pub(crate) fn has_hdr(&self) -> bool {
        self.has_hdr
    }

    /// Draws the surface with this index, if there is something to show.
    pub(crate) fn draw(&self, index: usize, pipeline: &wgpu::RenderPipeline, pass: &mut wgpu::RenderPass<'_>) {
        let Some(Some(draw)) = self.draws.get(index) else { return };
        match draw {
            Draw::Video(video) => {
                pass.set_pipeline(pipeline);
                pass.set_bind_group(1, video, &[]);
                pass.draw(0..4, 0..1);
            }
            Draw::Glow(light) => {
                if let Some(glow) = &self.glow {
                    glow.draw(light, pass);
                }
            }
            Draw::Sphere(wrapped) => {
                if let Some(sphere) = &self.sphere {
                    sphere.draw(wrapped, pass);
                }
            }
        }
    }

    fn prepare_one(
        &mut self,
        tools: &GlowTools,
        index: usize,
        surface: &PaintSurface,
        mut frame: VideoFrame,
    ) -> Result<Draw> {
        let GlowTools { device, queue, .. } = *tools;
        let keepalive = frame.keepalive.clone();
        let glow = keepalive.downcast_ref::<VideoGlow>();
        if let Some(glow) = glow {
            frame.keepalive = glow.held().context("the light has no picture")?;
        }
        let mut look = None;
        if let Some(sphere) = keepalive.downcast_ref::<SphereVideo>() {
            let (into, held) = sphere.held().context("the video has no picture")?;
            frame.keepalive = held;
            look = Some(into);
        }
        let has_wide_formats = device
            .features()
            .contains(wgpu::Features::TEXTURE_FORMAT_16BIT_NORM)
            && self.without < Without::Extras;
        let was_ten_bit = frame.ten_bit;
        frame.ten_bit &= has_wide_formats;
        let at = self.textures(device, queue, &frame, was_ten_bit)?;
        let textures = &self.textures[at];
        #[cfg(target_os = "android")]
        if let VideoPicture::HardwareBuffer(buffer) = &frame.picture
            && let Some(on_samples) = buffer.wanted_samples()
        {
            let scale = scale(was_ten_bit, frame.ten_bit);
            let planes = [&textures.luma, &textures.chroma];
            read_back(device, queue, planes, was_ten_bit, scale, on_samples)?;
        }
        let no_bars = self.no_bars.get_or_insert_with(|| no_bars(device));

        if let Some(glow) = glow {
            let pipeline = self.glow.get_or_insert_with(|| GlowPipeline::new(tools));
            let views = [&textures.luma_view, &textures.chroma_view, no_bars];
            let light = if let Some((look, aspect)) = glow.sphere() {
                let sphere = self.sphere.get_or_insert_with(|| SpherePipeline::new(tools));
                let [luma, chroma] = &sphere.copy(tools, &look, &frame, aspect, views);
                let source = GlowSource { luma, chroma, no_bars, aspect, view: Some(look.view) };
                pipeline.prepare(tools, surface, &frame, glow, &source)
            } else {
                let [luma, chroma, no_bars] = views;
                let aspect = frame.size.width.0.max(1) as f32 / frame.size.height.0.max(1) as f32;
                let source = GlowSource { luma, chroma, no_bars, aspect, view: None };
                pipeline.prepare(tools, surface, &frame, glow, &source)
            };
            return Ok(Draw::Glow(light));
        }

        while self.params.len() <= index {
            self.params.push(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("video_params"),
                size: size_of::<VideoParams>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
        }
        let bars = self.glow.as_ref().filter(|_| look.is_none()).and_then(GlowPipeline::bars);
        let mut numbers = VideoParams::new(surface, &frame);
        if tools.headroom > 1.0
            && let Some(hdr) = HdrParams::above_white(frame.transfer, tools.headroom, frame.filter)
        {
            numbers.hdr = hdr.rows();
        }
        numbers.options[3] = if bars.is_some() { 1.0 } else { 0.0 };
        let params = &self.params[index];
        queue.write_buffer(params, 0, numbers.as_bytes());
        let views = [&textures.luma_view, &textures.chroma_view, bars.unwrap_or(no_bars)];
        let video = video_group(device, tools.videos_layout, tools.sampler, params, views);
        let Some(look) = look else { return Ok(Draw::Video(video)) };
        let sphere = self.sphere.get_or_insert_with(|| SpherePipeline::new(tools));
        Ok(Draw::Sphere(sphere.prepare(tools, surface, &frame, &look, video)))
    }

    // The place of the frame's textures, which are uploaded if they aren't there yet.
    fn textures(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        frame: &VideoFrame,
        was_ten_bit: bool,
    ) -> Result<usize> {
        if let Some(at) = self.textures.iter().position(|known| known.id == frame.id) {
            self.textures[at].is_used = true;
            return Ok(at);
        }
        let format = PlaneFormat {
            width: u32::try_from(frame.size.width.0).context("the picture has no width")?,
            height: u32::try_from(frame.size.height.0).context("the picture has no height")?,
            ten_bit: frame.ten_bit,
        };
        format.check_size(device.limits().max_texture_dimension_2d)?;
        let planes: &dyn VideoPlanes = match &frame.picture {
            VideoPicture::Planes(planes) => &**planes,
            #[cfg(target_os = "android")]
            VideoPicture::HardwareBuffer(buffer) => {
                if self.without >= Without::LentPictures {
                    buffer.refuse();
                    bail!("the next pictures come in memory");
                }
                let taken =
                    self.hardware_buffers.textures(device, queue, &**buffer, format, was_ten_bit, &frame.keepalive);
                let ([luma, chroma], lent) = taken.inspect_err(|_| buffer.refuse())?;
                let mut textures = VideoTextures::of(luma, chroma, format);
                (textures.id, textures.is_used) = (frame.id, true);
                textures.lent = Some(lent);
                self.textures.push(textures);
                return Ok(self.textures.len() - 1);
            }
            #[cfg(target_os = "linux")]
            VideoPicture::DmaBuf(buffers) => {
                let taken = if self.without >= Without::LentPictures {
                    Err(anyhow::anyhow!("a frame with such a picture failed"))
                } else if format.ten_bit == was_ten_bit {
                    self.dma_bufs.textures(device, &**buffers, format)
                } else {
                    Err(anyhow::anyhow!("no textures with 16 bits"))
                };
                match taken {
                    Ok([luma, chroma]) => {
                        let mut textures = VideoTextures::of(luma, chroma, format);
                        (textures.id, textures.is_used) = (frame.id, true);
                        textures.lent = Some(frame.keepalive.clone());
                        self.textures.push(textures);
                        return Ok(self.textures.len() - 1);
                    }
                    Err(error) => {
                        log::info!("a video's picture has to be copied: {error:#}");
                        buffers.planes().context("the picture can't be copied")?
                    }
                }
            }
        };
        format.check_planes(planes, was_ten_bit)?;

        // Writes to a texture wait for the frames that still read it.
        let free = self
            .textures
            .iter()
            .position(|known| !known.is_used && known.lent.is_none() && known.format == format);
        let at = free.unwrap_or_else(|| {
            self.textures.push(VideoTextures::new(device, format));
            self.textures.len() - 1
        });
        let textures = &mut self.textures[at];
        textures.write(queue, planes, was_ten_bit);
        (textures.id, textures.is_used) = (frame.id, true);
        Ok(at)
    }
}

impl PlaneFormat {
    /// Of luma, then of chroma.
    pub(crate) fn samples(self) -> [wgpu::TextureFormat; 2] {
        if self.ten_bit {
            [wgpu::TextureFormat::R16Unorm, wgpu::TextureFormat::Rg16Unorm]
        } else {
            [wgpu::TextureFormat::R8Unorm, wgpu::TextureFormat::Rg8Unorm]
        }
    }

    fn check_size(self, largest: u32) -> Result<()> {
        let Self { width, height, .. } = self;
        ensure!(
            width >= 2 && height >= 2 && width.is_multiple_of(2) && height.is_multiple_of(2),
            "a picture can't have {width}x{height} pixels"
        );
        ensure!(
            width.max(height) <= largest,
            "{width}x{height} is too large for the graphics card"
        );
        Ok(())
    }

    fn check_planes(self, planes: &dyn VideoPlanes, was_ten_bit: bool) -> Result<()> {
        let Self { width, height, .. } = self;
        let luma = width as usize * height as usize * if was_ten_bit { 2 } else { 1 };
        ensure!(
            planes.luma().len() == luma && planes.chroma().len() == luma / 2,
            "the picture doesn't have the size that it says"
        );
        Ok(())
    }
}

impl VideoTextures {
    fn new(device: &wgpu::Device, format: PlaneFormat) -> Self {
        let plane = |label, width, height, format| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: extent(width, height),
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
                texture_binding_view_dimension: None,
            })
        };
        let [one, two] = format.samples();
        let luma = plane("video_luma", format.width, format.height, one);
        let chroma = plane("video_chroma", format.width / 2, format.height / 2, two);
        Self::of(luma, chroma, format)
    }

    fn of(luma: wgpu::Texture, chroma: wgpu::Texture, format: PlaneFormat) -> Self {
        Self {
            id: 0,
            format,
            luma_view: luma.create_view(&wgpu::TextureViewDescriptor::default()),
            chroma_view: chroma.create_view(&wgpu::TextureViewDescriptor::default()),
            luma,
            chroma,
            is_used: false,
            lent: None,
        }
    }

    // Whoever lent the picture writes to it again once nobody has it, so the graphics card has to be
    // done with it first.
    fn give_back(self, queue: &wgpu::Queue) {
        if let Some(lent) = self.lent {
            queue.on_submitted_work_done(move || drop(lent));
        }
    }

    fn write(&self, queue: &wgpu::Queue, planes: &dyn VideoPlanes, was_ten_bit: bool) {
        let PlaneFormat { width, height, ten_bit } = self.format;
        let row = width * if ten_bit { 2 } else { 1 };
        let upload = |texture: &wgpu::Texture, plane: &[u8], width, height| {
            // The upper byte of each sample is the same picture with 8 bits.
            let narrow: Vec<u8>;
            let data = if was_ten_bit && !ten_bit {
                narrow = plane.iter().skip(1).step_by(2).copied().collect();
                &narrow
            } else {
                plane
            };
            queue.write_texture(
                texture.as_image_copy(),
                data,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row),
                    rows_per_image: None,
                },
                extent(width, height),
            );
        };
        upload(&self.luma, planes.luma(), width, height);
        upload(&self.chroma, planes.chroma(), width / 2, height / 2);
    }
}

fn extent(width: u32, height: u32) -> wgpu::Extent3d {
    wgpu::Extent3d {
        width,
        height,
        depth_or_array_layers: 1,
    }
}
