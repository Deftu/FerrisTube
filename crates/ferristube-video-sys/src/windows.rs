mod hdr_decoders;
mod read_back;

pub use hdr_decoders::HdrDecoders;

use std::ffi::c_void;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use anyhow::{Context, Result, bail, ensure};
use ffmpeg_next::codec::Context as CodecContext;
use ffmpeg_next::ffi::{
    AVBufferRef, AVFrame, AVHWDeviceContext, AVHWDeviceType, AVHWFramesContext, AVPixelFormat, av_buffer_ref,
    av_buffer_unref, av_hwdevice_ctx_alloc, av_hwdevice_ctx_init,
};
use ffmpeg_next::format::Pixel;
use ffmpeg_next::frame::Video;
use windows::Win32::Foundation::{CloseHandle, GENERIC_ALL, HANDLE, HMODULE, S_OK};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_UNKNOWN;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_SHADER_RESOURCE, D3D11_BOX, D3D11_CREATE_DEVICE_VIDEO_SUPPORT, D3D11_RESOURCE_MISC_SHARED_KEYEDMUTEX,
    D3D11_RESOURCE_MISC_SHARED_NTHANDLE, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT,
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Multithread, ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT, DXGI_FORMAT_NV12, DXGI_FORMAT_P010, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1, IDXGIKeyedMutex, IDXGIResource1};
use windows::core::{Interface, PCWSTR};

const RENDERER_TIMEOUT_MS: u32 = 100;

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

// Must match the first fields of FFmpeg's `AVD3D11VADeviceContext`.
#[repr(C)]
struct D3d11vaDevice {
    device: *mut c_void,
    // FFmpeg fills in the rest from `device`.
    _context: *mut c_void,
}

pub struct Gpu {
    hardware: *mut AVBufferRef,
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    pool: Vec<Arc<Texture>>,
}

// SAFETY: one thread owns it, and the device has multithread protection on.
unsafe impl Send for Gpu {}

impl Gpu {
    pub fn open(adapter: Option<i64>) -> Result<Self> {
        // FFmpeg would create its device through DXGI 1.0, where shared textures can't have a mutex.
        let (device, context) = create_device(adapter)?;
        // SAFETY: a new hardware context is zeroed until it's initialised, and takes over the
        // device reference it's given.
        unsafe {
            let mut hardware = av_hwdevice_ctx_alloc(AVHWDeviceType::AV_HWDEVICE_TYPE_D3D11VA);
            ensure!(!hardware.is_null(), "FFmpeg was built without Direct3D 11 decoding");
            let hw = (*(*hardware).data.cast::<AVHWDeviceContext>()).hwctx.cast::<D3d11vaDevice>();
            (*hw).device = device.clone().into_raw();
            let code = av_hwdevice_ctx_init(hardware);
            if code < 0 {
                av_buffer_unref(&mut hardware);
                bail!("no Direct3D video device: {}", ffmpeg_next::Error::from(code));
            }
            Ok(Self { hardware, device, context, pool: Vec::new() })
        }
    }

    // Whether there is anything to attach.
    pub fn decodes(&self) -> bool {
        true
    }

    pub fn attach(&self, decoder: &mut CodecContext) {
        // SAFETY: the decoder owns the new reference.
        unsafe { (*decoder.as_mut_ptr()).hw_device_ctx = av_buffer_ref(self.hardware) };
    }

    pub fn is_hardware_frame(frame: &Video) -> bool {
        frame.format() == Pixel::D3D11
    }

    // After a driver restart or a pulled graphics card, only a new `Gpu` works.
    pub fn is_lost(&self) -> bool {
        is_removed(&self.device)
    }

    pub fn copy(&mut self, frame: &Video) -> Result<Arc<Texture>> {
        ensure!(Self::is_hardware_frame(frame), "not a hardware frame");
        let (width, height) = even_size(frame);
        let target = self.texture(width, height, has_ten_bits(frame))?;
        // SAFETY: D3D11 frames hold the texture in `data[0]` and its slice index in `data[1]`.
        unsafe {
            let raw: *const AVFrame = frame.as_ptr();
            let texture = (*raw).data[0].cast::<c_void>();
            let source = ID3D11Texture2D::from_raw_borrowed(&texture).context("the decoder gave no texture")?;
            let slice = (*raw).data[1] as usize as u32;
            let area = D3D11_BOX { left: 0, top: 0, front: 0, right: width, bottom: height, back: 1 };
            target.write(|to| self.context.CopySubresourceRegion(to, 0, 0, 0, 0, source, slice, Some(&area)))?;
            self.context.Flush();
        }
        Ok(target)
    }

    pub fn upload(&mut self, frame: &Video, scratch: &mut Vec<u8>) -> Result<Arc<Texture>> {
        let (width, height) = even_size(frame);
        let is_ten_bit = frame.format() == Pixel::P010LE;
        ensure!(is_ten_bit || frame.format() == Pixel::NV12, "software frames must be NV12 or P010");
        let target = self.texture(width, height, is_ten_bit)?;
        let (w, h) = (width as usize * if is_ten_bit { 2 } else { 1 }, height as usize);
        scratch.clear();
        scratch.reserve(w * h * 3 / 2);
        for (plane, rows) in [(0, h), (1, h / 2)] {
            let stride = frame.stride(plane);
            for row in frame.data(plane).chunks(stride.max(1)).take(rows) {
                scratch.extend_from_slice(row.get(..w).context("the frame is too small")?);
            }
        }
        ensure!(scratch.len() == w * h * 3 / 2, "the frame is too small");
        // SAFETY: `scratch` holds both planes at a pitch of `w`, as uploads of these formats expect.
        unsafe {
            target.write(|to| self.context.UpdateSubresource(to, 0, None, scratch.as_ptr().cast(), w as u32, 0))?;
            self.context.Flush();
        }
        Ok(target)
    }

    fn texture(&mut self, width: u32, height: u32, is_ten_bit: bool) -> Result<Arc<Texture>> {
        let wanted = (width, height, is_ten_bit);
        let fits = |texture: &Texture| (texture.width, texture.height, texture.is_ten_bit) == wanted;
        self.pool.retain(|texture| fits(texture) || Arc::strong_count(texture) > 1);
        if let Some(free) = self.pool.iter().find(|texture| fits(texture) && Arc::strong_count(texture) == 1) {
            return Ok(free.clone());
        }
        let texture = Arc::new(Texture::new(&self.device, width, height, is_ten_bit)?);
        self.pool.push(texture.clone());
        Ok(texture)
    }
}

impl Drop for Gpu {
    fn drop(&mut self) {
        // SAFETY: decoders hold their own references.
        unsafe { av_buffer_unref(&mut self.hardware) };
    }
}

fn is_removed(device: &ID3D11Device) -> bool {
    // SAFETY: the device is alive, and this call is free-threaded.
    unsafe { device.GetDeviceRemovedReason() }.is_err()
}

fn has_ten_bits(frame: &Video) -> bool {
    // SAFETY: a hardware frame refers to the context of its pool, which says how the pictures are stored.
    let format = unsafe {
        let pool = (*frame.as_ptr()).hw_frames_ctx;
        (!pool.is_null()).then(|| (*(*pool).data.cast::<AVHWFramesContext>()).sw_format)
    };
    format == Some(AVPixelFormat::AV_PIX_FMT_P010LE)
}

// Both formats need even sides.
fn even_size(frame: &Video) -> (u32, u32) {
    ((frame.width() & !1).max(2), (frame.height() & !1).max(2))
}

fn create_device(luid: Option<i64>) -> Result<(ID3D11Device, ID3D11DeviceContext)> {
    // SAFETY: every interface is owned by a local, and the out pointers live through the call.
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1()?;
        let mut adapter = factory.EnumAdapters1(0).context("no graphics adapter found")?;
        for index in 0.. {
            let Ok(candidate) = factory.EnumAdapters1(index) else { break };
            let id = candidate.GetDesc1()?.AdapterLuid;
            if Some((i64::from(id.HighPart) << 32) | i64::from(id.LowPart)) == luid {
                adapter = candidate;
                break;
            }
        }
        let (mut device, mut context) = (None, None);
        D3D11CreateDevice(
            &adapter,
            D3D_DRIVER_TYPE_UNKNOWN,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut context),
        )
        .context("creating a Direct3D device")?;
        let (device, context) = device.zip(context).context("Direct3D gave no device")?;
        let _ = context.cast::<ID3D11Multithread>()?.SetMultithreadProtected(true);
        Ok((device, context))
    }
}

fn format(is_ten_bit: bool) -> DXGI_FORMAT {
    if is_ten_bit { DXGI_FORMAT_P010 } else { DXGI_FORMAT_NV12 }
}

pub struct Texture {
    texture: ID3D11Texture2D,
    mutex: IDXGIKeyedMutex,
    handle: HANDLE,
    pub id: u64,
    pub width: u32,
    pub height: u32,
    // P010 instead of NV12: each sample takes 16 bits, and the upper 10 count.
    pub is_ten_bit: bool,
}

// SAFETY: Direct3D resources can be used from any thread, and the keyed mutex orders access.
unsafe impl Send for Texture {}
// SAFETY: as above.
unsafe impl Sync for Texture {}

impl Texture {
    fn new(device: &ID3D11Device, width: u32, height: u32, is_ten_bit: bool) -> Result<Self> {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            MipLevels: 1,
            ArraySize: 1,
            Format: format(is_ten_bit),
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
            CPUAccessFlags: 0,
            MiscFlags: (D3D11_RESOURCE_MISC_SHARED_NTHANDLE.0 | D3D11_RESOURCE_MISC_SHARED_KEYEDMUTEX.0) as u32,
        };
        // SAFETY: the description is complete, and the handle is closed in `Drop`.
        unsafe {
            let mut texture = None;
            device
                .CreateTexture2D(&desc, None, Some(&mut texture))
                .with_context(|| format!("creating a shared {width}x{height} texture"))?;
            let texture = texture.context("Direct3D gave no texture")?;
            let handle = texture.cast::<IDXGIResource1>()?.CreateSharedHandle(None, GENERIC_ALL.0, PCWSTR::null())?;
            Ok(Self {
                mutex: texture.cast()?,
                texture,
                handle,
                id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
                width,
                height,
                is_ten_bit,
            })
        }
    }

    pub fn handle(&self) -> isize {
        self.handle.0 as isize
    }

    // True once the device that made it is gone, and the picture with it.
    pub fn is_lost(&self) -> bool {
        // SAFETY: the texture is alive, and `GetDevice` returns a new reference.
        unsafe { self.texture.GetDevice() }.is_ok_and(|device| is_removed(&device))
    }

    fn write(&self, copy: impl FnOnce(&ID3D11Texture2D)) -> Result<()> {
        // SAFETY: the raw call is used because windows-rs reports a timeout as success.
        let acquired = unsafe {
            (Interface::vtable(&self.mutex).AcquireSync)(Interface::as_raw(&self.mutex), 0, RENDERER_TIMEOUT_MS)
        };
        ensure!(acquired == S_OK, "the window is still drawing this texture");
        copy(&self.texture);
        // SAFETY: the mutex was acquired above.
        unsafe { self.mutex.ReleaseSync(0) }.context("releasing a shared texture")
    }
}

impl Drop for Texture {
    fn drop(&mut self) {
        // SAFETY: the handle is ours, and nothing uses it once the last owner is gone.
        if let Err(error) = unsafe { CloseHandle(self.handle) } {
            log::warn!("closing a shared texture: {error}");
        }
    }
}
