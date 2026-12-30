// Written for FerrisTube. See PATCHES.md.
use std::{
    cell::RefCell,
    sync::{Arc, Weak},
};

use anyhow::Result;
use parking_lot::Mutex;
use windows::Win32::{
    Foundation::HWND,
    Graphics::{
        DirectComposition::{IDCompositionDevice, IDCompositionTarget, IDCompositionVisual},
        Dxgi::IDXGISwapChain1,
    },
};

thread_local! {
    // Windows are drawn on the thread that owns them.
    static CURTAINS: RefCell<Option<(isize, Weak<Curtain>)>> = const { RefCell::new(None) };
}

/// Where the content of a window shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShownIn {
    /// In the window itself. The curtain is empty.
    Window,
    /// In the curtain, this many pixels from its corner. The window itself is empty.
    Curtain([i32; 2]),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Wish {
    None,
    Some(ShownIn),
    Failed,
}

/// Another window that shows the content of one, so that nobody sees that one change its place and
/// size, which Windows never does together with its content.
///
/// While this exists, the window is transparent where nothing is drawn.
pub struct Curtain {
    pub(crate) window: isize,
    wish: Mutex<Wish>,
}

impl Curtain {
    /// `window` is an empty one of this thread without a redirection bitmap. Only one window at a time
    /// can have a curtain.
    pub fn over(covered: isize, window: isize) -> Arc<Self> {
        let this = Arc::new(Self {
            window,
            wish: Mutex::new(Wish::None),
        });
        CURTAINS.set(Some((covered, Arc::downgrade(&this))));
        this
    }

    /// Moves the content after one of the next frames, in one step for the eye. Content of a new size
    /// waits for its second frame, because the first one may not be ready.
    pub fn show_in(&self, place: ShownIn) {
        let mut wish = self.wish.lock();
        if *wish != Wish::Failed {
            *wish = Wish::Some(place);
        }
    }

    /// Whether the content is where it was asked for.
    pub fn is_settled(&self) -> bool {
        *self.wish.lock() == Wish::None
    }

    /// Whether the content can't be moved, so that it stays in its window.
    pub fn has_failed(&self) -> bool {
        *self.wish.lock() == Wish::Failed
    }

    pub(crate) fn of(covered: isize) -> Option<Arc<Self>> {
        CURTAINS.with_borrow(|curtain| {
            let (window, curtain) = curtain.as_ref()?;
            curtain.upgrade().filter(|_| *window == covered)
        })
    }

    pub(crate) fn wish(&self) -> Option<ShownIn> {
        match *self.wish.lock() {
            Wish::Some(place) => Some(place),
            _ => None,
        }
    }

    pub(crate) fn settle(&self, has_worked: bool) {
        *self.wish.lock() = if has_worked { Wish::None } else { Wish::Failed };
    }
}

pub(crate) struct CurtainVisual {
    curtain: Weak<Curtain>,
    target: IDCompositionTarget,
    visual: IDCompositionVisual,
    pub(crate) has_content: bool,
}

impl CurtainVisual {
    pub(crate) fn new(device: &IDCompositionDevice, curtain: &Arc<Curtain>) -> Result<Self> {
        // SAFETY: whoever made the curtain keeps its window until the curtain is gone.
        unsafe {
            let target = device.CreateTargetForHwnd(HWND(curtain.window as *mut _), true)?;
            Ok(Self {
                curtain: Arc::downgrade(curtain),
                target,
                visual: device.CreateVisual()?,
                has_content: false,
            })
        }
    }

    pub(crate) fn belongs_to(&self, curtain: &Arc<Curtain>) -> bool {
        self.curtain.as_ptr() == Arc::as_ptr(curtain)
    }

    // Shows only once the device commits, together with everything else that changed.
    pub(crate) fn show(
        &mut self,
        content: Option<(&IDXGISwapChain1, [i32; 2])>,
    ) -> windows::core::Result<()> {
        // SAFETY: all of them belong to the same device.
        unsafe {
            if let Some((swap_chain, [left, top])) = content {
                self.visual.SetOffsetX2(left as f32)?;
                self.visual.SetOffsetY2(top as f32)?;
                self.visual.SetContent(swap_chain)?;
                self.target.SetRoot(&self.visual)?;
            } else {
                self.target.SetRoot(None::<&IDCompositionVisual>)?;
            }
        }
        self.has_content = content.is_some();
        Ok(())
    }
}
