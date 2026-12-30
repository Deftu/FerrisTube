// Written for FerrisTube. See PATCHES.md.
mod import;
mod ycbcr_pass;

use anyhow::{Context as _, Result};
use gpui::VideoHardwareBuffer;
use std::{any::Any, sync::Arc};

use crate::wgpu_video::PlaneFormat;
use import::Importer;
pub(crate) use import::open_device;
use ycbcr_pass::YcbcrPass;

/// Reads the pictures of Android's decoders. Only the driver knows how they are stored, and wgpu has no
/// textures for that, so each one is copied once on the graphics card.
#[derive(Default)]
pub(crate) struct HardwareBuffers {
    importer: Option<Importer>,
    pass: Option<Arc<YcbcrPass>>,
    pool: Vec<Pooled>,
}

struct Pooled {
    format: PlaneFormat,
    textures: [wgpu::Texture; 2],
    /// Whoever shows them has it too.
    in_use: Arc<()>,
}

impl HardwareBuffers {
    /// Luma and chroma of the picture, and what to keep while they show.
    pub(crate) fn textures(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        buffer: &dyn VideoHardwareBuffer,
        format: PlaneFormat,
        was_ten_bit: bool,
        keepalive: &Arc<dyn Any + Send + Sync>,
    ) -> Result<([wgpu::Texture; 2], Arc<dyn Any + Send + Sync>)> {
        let importer = match &mut self.importer {
            Some(importer) if importer.fits(device) => importer,
            other => {
                // Whatever was made with another device went with it.
                (self.pass, self.pool) = (None, Vec::new());
                other.insert(Importer::new(device)?)
            }
        };
        let raw = buffer.buffer().context("the picture is gone")?;
        let source = importer.import(raw, format, keepalive)?;

        let targets = if was_ten_bit {
            // Every phone can draw into it, unlike textures with 16 bits.
            [wgpu::TextureFormat::Rgb10a2Unorm; 2]
        } else {
            [wgpu::TextureFormat::R8Unorm, wgpu::TextureFormat::Rg8Unorm]
        };
        let pass = match &mut self.pass {
            Some(pass) if pass.fits(device, source.format, targets) => pass,
            other => other.insert(YcbcrPass::new(device, source.format, targets)?),
        };

        self.pool.retain(|pooled| {
            pooled.format == format && pooled.textures[0].format() == targets[0]
                || Arc::strong_count(&pooled.in_use) > 1
        });
        let free = self.pool.iter().position(|pooled| Arc::strong_count(&pooled.in_use) == 1);
        let at = free.unwrap_or_else(|| {
            self.pool.push(Pooled::new(device, format, targets));
            self.pool.len() - 1
        });
        let pooled = &self.pool[at];
        let scale = scale(was_ten_bit, format.ten_bit);
        pass.copy(queue, source, &pooled.textures, scale)?;
        Ok((pooled.textures.clone(), pooled.in_use.clone()))
    }
}

/// The shader for videos expects P010, whose 10 bits are the upper ones of 16, or 8 bits.
pub(crate) fn scale(was_ten_bit: bool, is_ten_bit: bool) -> f32 {
    match (was_ten_bit, is_ten_bit) {
        (true, true) => 1023.0 * 64.0 / 65535.0,
        (true, false) => 1023.0 / 1020.0,
        _ => 1.0,
    }
}

impl Pooled {
    fn new(device: &wgpu::Device, format: PlaneFormat, targets: [wgpu::TextureFormat; 2]) -> Self {
        let texture = |label, divisor, target| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: format.width / divisor,
                    height: format.height / divisor,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: target,
                usage: wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
                texture_binding_view_dimension: None,
            })
        };
        let textures = [texture("video_luma", 1, targets[0]), texture("video_chroma", 2, targets[1])];
        Self { format, textures, in_use: Arc::new(()) }
    }
}
