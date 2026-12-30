use std::rc::Rc;

use anyhow::{Context, Result};
use gpui::{App, Window};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
};
use windows::Win32::UI::Shell::{
    ITaskbarList3, TBPF_ERROR, TBPF_INDETERMINATE, TBPF_NOPROGRESS, TBPF_NORMAL, TBPF_PAUSED, TaskbarList,
};

use super::on_top::handle;
use crate::Progress;

const FULL: u64 = 100;

pub struct Taskbar {
    list: Rc<List>,
    window: HWND,
}

struct List {
    // Let go of before `_com`, in this order.
    list: ITaskbarList3,
    _com: Com,
}

// GPUI ends COM before it drops the app's own state. Without a share of its own, the list's code would be gone by the
// time the list is released.
struct Com;

impl Com {
    fn start() -> Result<Self> {
        // SAFETY: it has no conditions, and every success is matched by the call in `drop`, on the same thread, as
        // `Rc` keeps this there.
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
        Ok(Self)
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        // SAFETY: see `start`. What was made with it is released already.
        unsafe { CoUninitialize() };
    }
}

impl Taskbar {
    pub fn of(window: &Window) -> Result<Self> {
        let window = handle(window).context("the window has no handle")?;
        let com = Com::start().context("COM didn't start")?;
        // SAFETY: COM has started on this thread.
        let list: ITaskbarList3 = unsafe { CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER)? };
        // SAFETY: it has no conditions.
        unsafe { list.HrInit()? };
        Ok(Self { list: Rc::new(List { list, _com: com }), window })
    }

    pub fn show(&self, progress: Progress, cx: &App) {
        let (list, window) = (self.list.clone(), self.window);
        let (state, percent) = match progress {
            Progress::None => (TBPF_NOPROGRESS, None),
            Progress::Unknown => (TBPF_INDETERMINATE, None),
            Progress::Running(percent) => (TBPF_NORMAL, Some(percent)),
            Progress::Paused(percent) => (TBPF_PAUSED, Some(percent)),
            Progress::Failed(percent) => (TBPF_ERROR, Some(percent)),
        };
        // Messages for the window can arrive during these calls, which GPUI can't handle while it's borrowed.
        let show = async move {
            let list = &list.list;
            // SAFETY: these fail without harm if the window is gone by now.
            let result = unsafe {
                let value = percent.map_or(Ok(()), |percent| list.SetProgressValue(window, percent.into(), FULL));
                // The value turns the state back to normal.
                value.and_then(|()| list.SetProgressState(window, state))
            };
            if let Err(error) = result {
                log::warn!("the taskbar doesn't show the progress: {error}");
            }
        };
        cx.foreground_executor().spawn(show).detach();
    }
}
