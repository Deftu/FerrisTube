// Written for FerrisTube. See PATCHES.md.
use std::{
    cell::RefCell,
    sync::{Arc, Weak},
};

use anyhow::{Context, Result};
use gpui::{Bounds, ScaledPixels};
use parking_lot::Mutex;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_SHADER_RESOURCE, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT, ID3D11Device,
    ID3D11DeviceContext, ID3D11ShaderResourceView, ID3D11Texture2D,
};

thread_local! {
    // Windows are drawn on the thread that owns them.
    static WANTED: RefCell<Option<Wanted>> = const { RefCell::new(None) };
}

struct Wanted {
    window: isize,
    size: Option<[u32; 2]>,
    frame: Weak<LastFrame>,
}

/// A copy of one frame of a window, which stays on the graphics card. A [`gpui::VideoSource`] draws it
/// by giving it as the `keepalive` of its frame. The other fields of the frame aren't used then.
#[derive(Default)]
pub struct LastFrame {
    texture: Mutex<Option<ID3D11ShaderResourceView>>,
    // The same frame on white instead of black.
    on_white: Mutex<Option<ID3D11ShaderResourceView>>,
    is_see_through: bool,
}

/// Draws a [`LastFrame`] that was made with [`LastFrame::see_through`] over what is already there. A
/// [`gpui::VideoSource`] asks for it by giving this as the `keepalive` of its frame.
pub struct SeeThrough {
    /// The frame to draw.
    pub frame: Arc<LastFrame>,
    /// Nothing is drawn here.
    pub hole: Bounds<ScaledPixels>,
    /// How round the corners of the hole are.
    pub hole_radius: ScaledPixels,
    /// 1 draws it as it was.
    pub opacity: f32,
}

impl LastFrame {
    /// Copies the next frame that `window` presents. Only one window can wait for a copy.
    pub fn of_next_present(window: isize) -> Arc<Self> {
        Self::default().wanted(window, None)
    }

    /// Draws the next frame of `window` here, with a size of its own, and not on the screen.
    pub fn instead_of_next_present(window: isize, size: [u32; 2]) -> Arc<Self> {
        Self::default().wanted(window, Some(size))
    }

    /// The same, but keeps what is see-through in that frame, for [`SeeThrough`].
    pub fn see_through(window: isize, size: [u32; 2]) -> Arc<Self> {
        let this = Self { is_see_through: true, ..Self::default() };
        this.wanted(window, Some(size))
    }

    fn wanted(self, window: isize, size: Option<[u32; 2]>) -> Arc<Self> {
        let this = Arc::new(self);
        let frame = Arc::downgrade(&this);
        WANTED.set(Some(Wanted {
            window,
            size,
            frame,
        }));
        this
    }

    /// Gives the memory back, also while a scene still refers to this.
    pub fn release(&self) {
        self.texture.lock().take();
        self.on_white.lock().take();
    }

    pub(crate) fn wanted_by(window: isize) -> Option<(Arc<Self>, Option<[u32; 2]>)> {
        WANTED.with_borrow_mut(|wanted| {
            let wanted = wanted.take_if(|wanted| wanted.window == window)?;
            Some((wanted.frame.upgrade()?, wanted.size))
        })
    }

    pub(crate) fn texture(&self) -> Option<ID3D11ShaderResourceView> {
        self.texture.lock().clone()
    }

    pub(crate) fn on_white(&self) -> Option<ID3D11ShaderResourceView> {
        self.on_white.lock().clone()
    }

    pub(crate) fn is_see_through(&self) -> bool {
        self.is_see_through
    }

    pub(crate) fn copy(
        &self,
        device: &ID3D11Device,
        context: &ID3D11DeviceContext,
        shown: &ID3D11Texture2D,
        is_on_white: bool,
    ) -> Result<()> {
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        let (mut copy, mut view) = (None, None);
        // SAFETY: every object belongs to this device, both textures have the same description apart
        // from what they are used for.
        unsafe {
            shown.GetDesc(&mut desc);
            desc.Usage = D3D11_USAGE_DEFAULT;
            desc.BindFlags = D3D11_BIND_SHADER_RESOURCE.0 as u32;
            desc.CPUAccessFlags = 0;
            desc.MiscFlags = 0;
            device.CreateTexture2D(&desc, None, Some(&mut copy))?;
            let copy = copy.context("no texture for the copy")?;
            context.CopyResource(&copy, shown);
            device.CreateShaderResourceView(&copy, None, Some(&mut view))?;
        }
        let place = if is_on_white { &self.on_white } else { &self.texture };
        *place.lock() = view;
        Ok(())
    }
}
