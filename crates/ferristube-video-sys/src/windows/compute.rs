use std::marker::PhantomData;
use std::slice;

use anyhow::{Context, Result};
use windows::Win32::Graphics::Direct3D::D3D11_SRV_DIMENSION_TEXTURE2D;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_CONSTANT_BUFFER, D3D11_BIND_UNORDERED_ACCESS, D3D11_BOX, D3D11_BUFFER_DESC, D3D11_CPU_ACCESS_READ,
    D3D11_CPU_ACCESS_WRITE, D3D11_FILTER_MIN_MAG_LINEAR_MIP_POINT, D3D11_MAP_FLAG_DO_NOT_WAIT, D3D11_MAP_READ,
    D3D11_MAP_WRITE_DISCARD, D3D11_MAPPED_SUBRESOURCE, D3D11_RESOURCE_MISC_BUFFER_STRUCTURED, D3D11_SAMPLER_DESC,
    D3D11_SHADER_RESOURCE_VIEW_DESC, D3D11_SHADER_RESOURCE_VIEW_DESC_0, D3D11_TEX2D_SRV, D3D11_TEXTURE_ADDRESS_CLAMP,
    D3D11_USAGE_DEFAULT, D3D11_USAGE_DYNAMIC, D3D11_USAGE_STAGING, ID3D11Buffer, ID3D11ComputeShader, ID3D11Device,
    ID3D11DeviceContext, ID3D11SamplerState, ID3D11ShaderResourceView, ID3D11Texture2D, ID3D11UnorderedAccessView,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT_R8_UNORM, DXGI_FORMAT_R8G8_UNORM, DXGI_FORMAT_R16_UNORM, DXGI_FORMAT_R16G16_UNORM,
};
use windows::Win32::Graphics::Dxgi::DXGI_ERROR_WAS_STILL_DRAWING;
use windows::core::Interface;

const TARGETS: usize = 3;

// Luma and chroma of a picture.
pub type Views = [Option<ID3D11ShaderResourceView>; 2];

// Runs small programs on the decoder's own device.
pub struct Compute {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    sampler: ID3D11SamplerState,
}

// What a program writes into.
pub struct Target {
    buffer: ID3D11Buffer,
    view: ID3D11UnorderedAccessView,
}

// `P` is laid out like the constants of the shader, in rows of 16 bytes.
pub struct Program<P> {
    shader: ID3D11ComputeShader,
    params: ID3D11Buffer,
    laid_out: PhantomData<P>,
}

// Read by the processor, some time after the graphics card has written into it.
pub struct Staging {
    buffer: ID3D11Buffer,
    size: usize,
}

impl Compute {
    pub fn new(device: &ID3D11Device, context: &ID3D11DeviceContext) -> Result<Self> {
        let desc = D3D11_SAMPLER_DESC {
            Filter: D3D11_FILTER_MIN_MAG_LINEAR_MIP_POINT,
            AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
            AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
            AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
            MaxAnisotropy: 1,
            MaxLOD: f32::MAX,
            ..Default::default()
        };
        let mut sampler = None;
        // SAFETY: the description is complete.
        unsafe { device.CreateSamplerState(&desc, Some(&mut sampler)) }?;
        let sampler = sampler.context("Direct3D gave no sampler")?;
        Ok(Self { device: device.clone(), context: context.clone(), sampler })
    }

    pub fn device(&self) -> &ID3D11Device {
        &self.device
    }

    pub fn program<P>(&self, code: &[u8]) -> Result<Program<P>> {
        let mut shader = None;
        // SAFETY: the code comes from the compiler. Direct3D refuses it if it's damaged.
        unsafe { self.device.CreateComputeShader(code, None, Some(&mut shader)) }?;
        let desc = D3D11_BUFFER_DESC {
            ByteWidth: size_of::<P>() as u32,
            Usage: D3D11_USAGE_DYNAMIC,
            BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
            CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
            ..Default::default()
        };
        let shader = shader.context("Direct3D gave no shader")?;
        Ok(Program { shader, params: self.buffer(&desc)?, laid_out: PhantomData })
    }

    pub fn target(&self, count: usize, stride: usize) -> Result<Target> {
        let desc = D3D11_BUFFER_DESC {
            ByteWidth: (count * stride) as u32,
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_UNORDERED_ACCESS.0 as u32,
            CPUAccessFlags: 0,
            MiscFlags: D3D11_RESOURCE_MISC_BUFFER_STRUCTURED.0 as u32,
            StructureByteStride: stride as u32,
        };
        let buffer = self.buffer(&desc)?;
        let mut view = None;
        // SAFETY: a structured buffer has only one possible view, so it needs no description.
        unsafe { self.device.CreateUnorderedAccessView(&buffer, None, Some(&mut view)) }?;
        Ok(Target { buffer, view: view.context("Direct3D gave no view")? })
    }

    pub fn staging(&self, size: usize) -> Result<Staging> {
        let desc = D3D11_BUFFER_DESC {
            ByteWidth: size as u32,
            Usage: D3D11_USAGE_STAGING,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            ..Default::default()
        };
        Ok(Staging { buffer: self.buffer(&desc)?, size })
    }

    fn buffer(&self, desc: &D3D11_BUFFER_DESC) -> Result<ID3D11Buffer> {
        let mut buffer = None;
        // SAFETY: the description is complete.
        unsafe { self.device.CreateBuffer(desc, None, Some(&mut buffer)) }?;
        buffer.context("Direct3D gave no buffer")
    }

    // For `run`, until `unbind`. The picture's lock has to be held for that long.
    pub fn bind<P>(&self, program: &Program<P>, views: &Views, targets: [Option<&Target>; TARGETS]) {
        let targets = targets.map(|target| target.map(|target| target.view.clone()));
        // SAFETY: every object belongs to this device, and the lists live through the calls.
        unsafe {
            self.context.CSSetShader(&program.shader, None);
            self.context.CSSetConstantBuffers(0, Some(&[Some(program.params.clone())]));
            self.context.CSSetSamplers(0, Some(&[Some(self.sampler.clone())]));
            self.context.CSSetShaderResources(0, Some(views));
            self.context.CSSetUnorderedAccessViews(0, TARGETS as u32, Some(targets.as_ptr()), None);
        }
    }

    pub fn run<P>(&self, program: &Program<P>, params: &P, groups: u32) -> Result<()> {
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        // SAFETY: the buffer was made as large as `P`. Writing with "discard" never waits.
        unsafe {
            self.context.Map(&program.params, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut mapped))?;
            mapped.pData.cast::<P>().copy_from_nonoverlapping(params, 1);
            self.context.Unmap(&program.params, 0);
            self.context.Dispatch(groups, 1, 1);
        }
        Ok(())
    }

    pub fn unbind(&self) {
        let targets: [Option<ID3D11UnorderedAccessView>; TARGETS] = [None, None, None];
        // SAFETY: the list lives through the call.
        unsafe {
            self.context.CSSetShaderResources(0, Some(&[None, None]));
            self.context.CSSetUnorderedAccessViews(0, TARGETS as u32, Some(targets.as_ptr()), None);
        }
    }

    // Only starts it.
    pub fn copy(&self, from: &Target, to: &Staging, size: usize) {
        let part = D3D11_BOX { left: 0, top: 0, front: 0, right: size.min(to.size) as u32, bottom: 1, back: 1 };
        // SAFETY: both are buffers of this device, and Direct3D leaves out what is past the end of the first one.
        unsafe { self.context.CopySubresourceRegion(&to.buffer, 0, 0, 0, 0, &from.buffer, 0, Some(&part)) };
    }

    pub fn flush(&self) {
        // SAFETY: the context is alive.
        unsafe { self.context.Flush() };
    }

    // False if the graphics card isn't done with it. Never waits.
    pub fn read(&self, staging: &Staging, take: impl FnOnce(&[u8])) -> Result<bool> {
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        // SAFETY: the raw call is used because "still drawing" isn't an error here, and making one allocates.
        let answer = unsafe {
            (Interface::vtable(&self.context).Map)(
                Interface::as_raw(&self.context),
                Interface::as_raw(&staging.buffer),
                0,
                D3D11_MAP_READ,
                D3D11_MAP_FLAG_DO_NOT_WAIT.0 as u32,
                &mut mapped,
            )
        };
        if answer == DXGI_ERROR_WAS_STILL_DRAWING {
            return Ok(false);
        }
        answer.ok().context("reading what the graphics card found")?;
        // SAFETY: a mapped buffer has all of its bytes in one piece, and stays there until it's unmapped.
        unsafe {
            take(slice::from_raw_parts(mapped.pData.cast::<u8>(), staging.size));
            self.context.Unmap(&staging.buffer, 0);
        }
        Ok(true)
    }
}

pub fn views(device: &ID3D11Device, texture: &ID3D11Texture2D, is_ten_bit: bool) -> Result<Views> {
    let formats = if is_ten_bit {
        [DXGI_FORMAT_R16_UNORM, DXGI_FORMAT_R16G16_UNORM]
    } else {
        [DXGI_FORMAT_R8_UNORM, DXGI_FORMAT_R8G8_UNORM]
    };
    let mut views = [None, None];
    for (view, format) in views.iter_mut().zip(formats) {
        let desc = D3D11_SHADER_RESOURCE_VIEW_DESC {
            Format: format,
            ViewDimension: D3D11_SRV_DIMENSION_TEXTURE2D,
            Anonymous: D3D11_SHADER_RESOURCE_VIEW_DESC_0 {
                Texture2D: D3D11_TEX2D_SRV { MostDetailedMip: 0, MipLevels: 1 },
            },
        };
        // SAFETY: the format picks a plane of the texture.
        unsafe { device.CreateShaderResourceView(texture, Some(&desc), Some(view)) }?;
    }
    Ok(views)
}
