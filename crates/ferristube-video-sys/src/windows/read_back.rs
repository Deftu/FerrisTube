use std::slice;
use std::thread::sleep;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, ensure};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CPU_ACCESS_READ, D3D11_MAP_FLAG_DO_NOT_WAIT, D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE, D3D11_TEXTURE2D_DESC,
    D3D11_USAGE_STAGING,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC;
use windows::Win32::Graphics::Dxgi::DXGI_ERROR_WAS_STILL_DRAWING;

use super::{Texture, format};

const PATIENCE: Duration = Duration::from_secs(2);
const CHECK: Duration = Duration::from_millis(2);

impl Texture {
    // The picture's luma, then its chroma, without gaps between the rows. With 10 bits, each sample
    // takes two bytes, the lower one first. Waits for the graphics card.
    pub fn read_back(&self) -> Result<Vec<u8>> {
        let sample = if self.is_ten_bit { 2 } else { 1 };
        let (width, height) = (self.width as usize * sample, self.height as usize);
        let desc = D3D11_TEXTURE2D_DESC {
            Width: self.width,
            Height: self.height,
            MipLevels: 1,
            ArraySize: 1,
            Format: format(self.is_ten_bit),
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            MiscFlags: 0,
        };
        // SAFETY: both textures have the same size and format, and the device that made this one has
        // multithread protection on.
        let (context, copy) = unsafe {
            let device = self.texture.GetDevice()?;
            let mut copy = None;
            device.CreateTexture2D(&desc, None, Some(&mut copy)).context("creating a texture to read from")?;
            let copy = copy.context("Direct3D gave no texture")?;
            let context = device.GetImmediateContext()?;
            self.write(|picture| context.CopyResource(&copy, picture))?;
            context.Flush();
            (context, copy)
        };

        // Waiting inside `Map` would hold up the decoder, which uses the same context.
        let started = Instant::now();
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        loop {
            // SAFETY: the texture can be read by the processor, and `mapped` outlives the call.
            let answer = unsafe {
                context.Map(&copy, 0, D3D11_MAP_READ, D3D11_MAP_FLAG_DO_NOT_WAIT.0 as u32, Some(&mut mapped))
            };
            match answer {
                Ok(()) => break,
                Err(error) if error.code() == DXGI_ERROR_WAS_STILL_DRAWING => {
                    ensure!(started.elapsed() < PATIENCE, "the graphics card took too long");
                    sleep(CHECK);
                }
                Err(error) => return Err(error).context("reading the picture"),
            }
        }
        let (pitch, rows) = (mapped.RowPitch as usize, height + height / 2);
        let mut picture = Vec::with_capacity(width * rows);
        // SAFETY: a mapped NV12 or P010 texture is `height` rows of luma and half as many of chroma, all `pitch`
        // apart. The last one can be shorter, so only `width` bytes of each are read.
        unsafe {
            for row in 0..rows {
                picture.extend_from_slice(slice::from_raw_parts(mapped.pData.cast::<u8>().add(row * pitch), width));
            }
            context.Unmap(&copy, 0);
        }
        Ok(picture)
    }
}
