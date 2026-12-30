// Written for FerrisTube. See PATCHES.md.
use std::{
    slice,
    thread::sleep,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, ensure};
use gpui::{DisplayLight, HdrParams, VideoTransfer};
use parking_lot::Mutex;
use windows::{
    Win32::{
        Graphics::{
            Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST,
            Direct3D11::{
                D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE, D3D11_QUERY_DESC,
                D3D11_QUERY_EVENT, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT, ID3D11BlendState,
                ID3D11Buffer, ID3D11Device, ID3D11DeviceContext, ID3D11PixelShader, ID3D11Query,
                ID3D11RenderTargetView, ID3D11ShaderResourceView, ID3D11Texture2D,
                ID3D11VertexShader,
            },
            Dxgi::{
                Common::{
                    DXGI_COLOR_SPACE_RGB_FULL_G10_NONE_P709, DXGI_FORMAT,
                    DXGI_FORMAT_R16G16B16A16_FLOAT, DXGI_SAMPLE_DESC,
                },
                IDXGISwapChain1, IDXGISwapChain3,
            },
        },
    },
    core::{BOOL, Interface},
};

use crate::directx_renderer::{
    create_constant_buffer, create_fragment_shader, create_opaque_blend_state,
    create_vertex_shader,
    shader_resources::{ShaderModule, ShaderStage, shader_bytes},
    update_buffer,
};

/// Linear colors, which can be brighter than white.
pub(crate) const HDR_FORMAT: DXGI_FORMAT = DXGI_FORMAT_R16G16B16A16_FLOAT;

const PATIENCE: Duration = Duration::from_millis(100);

static LIGHTS: Mutex<Vec<(isize, DisplayLight)>> = Mutex::new(Vec::new());

/// What was last told about the display that `window` is on. Nothing if it isn't in HDR mode.
pub fn display_light(window: isize) -> Option<DisplayLight> {
    let lights = LIGHTS.lock();
    lights.iter().find(|(of, _)| *of == window).map(|(_, light)| *light)
}

/// Tells the window's renderer about its display, from any thread. The next frame follows it.
pub fn set_display_light(window: isize, light: Option<DisplayLight>) {
    let mut lights = LIGHTS.lock();
    lights.retain(|(of, _)| *of != window);
    lights.extend(light.map(|light| (window, light)));
}

/// A window whose swap chain takes linear colors. The window is drawn next to it as in SDR, so that everything in it
/// blends in the same way, and is turned into light at the end.
pub(crate) struct HdrOutput {
    scene: Option<ID3D11ShaderResourceView>,
    output: Option<ID3D11RenderTargetView>,
    shaders: OutputShaders,
}

#[derive(Clone)]
struct OutputShaders {
    vertex: ID3D11VertexShader,
    fragment: ID3D11PixelShader,
    params: ID3D11Buffer,
    replace: ID3D11BlendState,
}

impl HdrOutput {
    /// With the texture that the window is drawn into.
    pub(crate) fn new(
        device: &ID3D11Device,
        swap_chain: &IDXGISwapChain1,
        width: u32,
        height: u32,
    ) -> Result<(Self, ID3D11Texture2D)> {
        let bytes = |stage| shader_bytes(ShaderModule::HdrOutput, stage);
        let shaders = OutputShaders {
            vertex: create_vertex_shader(device, bytes(ShaderStage::Vertex)?)?,
            fragment: create_fragment_shader(device, bytes(ShaderStage::Fragment)?)?,
            params: create_constant_buffer::<HdrParams>(device)?
                .context("HDR params buffer missing")?,
            replace: create_opaque_blend_state(device)?,
        };
        // SAFETY: the swap chain is alive.
        unsafe {
            let swap_chain: IDXGISwapChain3 = swap_chain.cast()?;
            swap_chain
                .SetColorSpace1(DXGI_COLOR_SPACE_RGB_FULL_G10_NONE_P709)
                .context("choosing linear colors")?;
        }
        Self::with(shaders, device, swap_chain, width, height)
    }

    /// The same for another size.
    pub(crate) fn resized(
        self,
        device: &ID3D11Device,
        swap_chain: &IDXGISwapChain1,
        width: u32,
        height: u32,
    ) -> Result<(Self, ID3D11Texture2D)> {
        Self::with(self.shaders, device, swap_chain, width, height)
    }

    /// Lets go of the swap chain, which can't be resized otherwise.
    pub(crate) fn release(&mut self) {
        (self.scene, self.output) = (None, None);
    }

    fn with(
        shaders: OutputShaders,
        device: &ID3D11Device,
        swap_chain: &IDXGISwapChain1,
        width: u32,
        height: u32,
    ) -> Result<(Self, ID3D11Texture2D)> {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            MipLevels: 1,
            ArraySize: 1,
            Format: HDR_FORMAT,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let (mut texture, mut scene, mut output) = (None, None, None);
        // SAFETY: the description is complete, the out pointers live through the calls, and the swap chain belongs to
        // this device.
        let texture = unsafe {
            device.CreateTexture2D(&desc, None, Some(&mut texture))?;
            let texture = texture.context("Direct3D gave no texture")?;
            device.CreateShaderResourceView(&texture, None, Some(&mut scene))?;
            let buffer: ID3D11Texture2D = swap_chain.GetBuffer(0)?;
            device.CreateRenderTargetView(&buffer, None, Some(&mut output))?;
            texture
        };
        Ok((Self { scene, output, shaders }, texture))
    }

    /// Fills the buffer that is presented next. The viewport still covers the whole window.
    pub(crate) fn write(&self, context: &ID3D11DeviceContext, light: DisplayLight) -> Result<()> {
        let params = HdrParams::new(VideoTransfer::Hlg, Some(light), None).context("no light")?;
        let shaders = &self.shaders;
        update_buffer(context, &shaders.params, &[params])?;
        // SAFETY: every object belongs to this device. The scene is no longer drawn into while it's read, and it's let
        // go of before the next frame draws into it.
        unsafe {
            context.OMSetRenderTargets(Some(slice::from_ref(&self.output)), None);
            context.OMSetBlendState(&shaders.replace, None, u32::MAX);
            context.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            context.VSSetShader(&shaders.vertex, None);
            context.PSSetShader(&shaders.fragment, None);
            context.PSSetConstantBuffers(4, Some(&[Some(shaders.params.clone())]));
            context.PSSetShaderResources(0, Some(slice::from_ref(&self.scene)));
            context.Draw(3, 0);
            context.PSSetShaderResources(0, Some(&[None]));
        }
        Ok(())
    }
}

/// Waits until everything drawn so far is there. Only for the rare moment when a window gets another swap chain.
pub(crate) fn wait_until_drawn(device: &ID3D11Device, context: &ID3D11DeviceContext) -> Result<()> {
    let desc = D3D11_QUERY_DESC { Query: D3D11_QUERY_EVENT, MiscFlags: 0 };
    let mut query: Option<ID3D11Query> = None;
    let mut is_drawn = BOOL(0);
    let started = Instant::now();
    // SAFETY: the query belongs to this device, and its answer is one `BOOL`, which stays as it is until it's known.
    unsafe {
        device.CreateQuery(&desc, Some(&mut query))?;
        let query = query.context("Direct3D gave no query")?;
        context.End(&query);
        context.Flush();
        while !is_drawn.as_bool() {
            ensure!(started.elapsed() < PATIENCE, "the graphics card took too long");
            context.GetData(
                &query,
                Some((&raw mut is_drawn).cast()),
                size_of::<BOOL>() as u32,
                0,
            )?;
            if !is_drawn.as_bool() {
                sleep(Duration::from_micros(200));
            }
        }
    }
    Ok(())
}
