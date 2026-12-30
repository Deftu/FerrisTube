// Written for FerrisTube. See PATCHES.md.
use anyhow::{Context as _, Result, ensure};
use std::thread;

/// Gets the samples of a picture: luma, then chroma, without gaps between the rows. With 10 bits each
/// takes two bytes, and the upper ones count.
pub type OnSamples = Box<dyn FnOnce(Vec<u8>) + Send>;

struct Plane {
    buffer: wgpu::Buffer,
    // In bytes, with the gap that the graphics card wants, and without it.
    pitch: usize,
    row: usize,
    channels: usize,
    is_packed: bool,
}

/// Copies the textures of a picture into memory, on a thread that waits for the graphics card. `scale` is
/// what its samples were multiplied with.
pub(crate) fn read_back(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    textures: [&wgpu::Texture; 2],
    is_ten_bit: bool,
    scale: f32,
    on_samples: OnSamples,
) -> Result<()> {
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("video_read_back") });
    let mut planes = Vec::with_capacity(textures.len());
    for (texture, channels) in textures.into_iter().zip([1, 2]) {
        let size = texture.format().block_copy_size(None).context("a picture that can't be copied")?;
        let row = texture.width() * size;
        let pitch = row.next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("video_read_back"),
            size: u64::from(pitch) * u64::from(texture.height()),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(pitch), rows_per_image: None },
            },
            texture.size(),
        );
        let is_packed = texture.format() == wgpu::TextureFormat::Rgb10a2Unorm;
        ensure!(is_packed || size as usize == channels, "a picture in {:?}", texture.format());
        planes.push(Plane { buffer, pitch: pitch as usize, row: row as usize, channels, is_packed });
    }
    let submission = queue.submit([encoder.finish()]).context("copying a picture")?;
    let device = device.clone();
    thread::spawn(move || {
        let samples = wait(&device, submission).and_then(|()| {
            let mut samples = Vec::new();
            for plane in &planes {
                plane.read(&device, is_ten_bit, scale, &mut samples)?;
            }
            Ok(samples)
        });
        match samples {
            Ok(samples) => on_samples(samples),
            Err(error) => log::warn!("a picture wasn't read back: {error:#}"),
        }
    });
    Ok(())
}

fn wait(device: &wgpu::Device, submission: wgpu::SubmissionIndex) -> Result<()> {
    device.poll(wgpu::PollType::Wait { submission_index: Some(submission), timeout: None }).context("waiting")?;
    Ok(())
}

impl Plane {
    fn read(&self, device: &wgpu::Device, is_ten_bit: bool, scale: f32, samples: &mut Vec<u8>) -> Result<()> {
        let (sender, receiver) = std::sync::mpsc::channel();
        self.buffer.slice(..).map_async(wgpu::MapMode::Read, move |mapped| drop(sender.send(mapped)));
        device.poll(wgpu::PollType::wait_indefinitely()).context("waiting for a picture")?;
        receiver.recv().context("nobody mapped the picture")?.context("mapping the picture")?;
        let bytes = self.buffer.slice(..).get_mapped_range()?;
        let most = if is_ten_bit { 1023.0 } else { 255.0 };
        for row in bytes.chunks(self.pitch) {
            let row = &row[..self.row];
            if !self.is_packed {
                samples.extend_from_slice(row);
                continue;
            }
            for texel in row.as_chunks::<4>().0 {
                let texel = u32::from_le_bytes(*texel);
                for channel in 0..self.channels {
                    let stored = (texel >> (10 * channel) & 0x3ff) as f32 / 1023.0;
                    let value = (stored / scale * most).round().clamp(0.0, most) as u16;
                    if is_ten_bit {
                        samples.extend_from_slice(&(value << 6).to_le_bytes());
                    } else {
                        samples.push(value as u8);
                    }
                }
            }
        }
        Ok(())
    }
}
