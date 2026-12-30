use std::ffi::c_void;
use std::sync::Arc;

use anyhow::Result;
use windows::Foundation::TypedEventHandler;
use windows::Graphics::Display::DisplayInformation;
use windows::System::DispatcherQueueController;
use windows::Win32::Graphics::Gdi::HMONITOR;
use windows::Win32::System::WinRT::{
    CreateDispatcherQueueController, DQTAT_COM_NONE, DQTYPE_THREAD_CURRENT, DispatcherQueueOptions,
    RO_INIT_SINGLETHREADED, RoInitialize,
};
use windows::core::{GUID, HRESULT, IInspectable, IInspectable_Vtbl, IUnknown, Interface, factory};

// `IDisplayInformationStaticsInterop` from windows.graphics.display.interop.h, which the bindings lack.
const INTEROP: GUID = GUID::from_u128(0x7449121c_382b_4705_8da7_a795ba482013);

#[repr(C)]
struct InteropVtbl {
    base: IInspectable_Vtbl,
    get_for_window: unsafe extern "system" fn(*mut c_void, *mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
    get_for_monitor: unsafe extern "system" fn(*mut c_void, HMONITOR, *const GUID, *mut *mut c_void) -> HRESULT,
}

// What Windows tells about displays by itself: HDR that is switched, and the brightness of SDR. Lives on a thread that
// handles messages.
pub struct Notices {
    interop: IUnknown,
    on_change: Arc<dyn Fn() + Send + Sync>,
    displays: Vec<Display>,
    _queue: DispatcherQueueController,
}

struct Display {
    monitor: HMONITOR,
    information: DisplayInformation,
    token: i64,
}

impl Drop for Display {
    fn drop(&mut self) {
        let _ = self.information.RemoveAdvancedColorInfoChanged(self.token);
    }
}

impl Notices {
    pub fn start(on_change: impl Fn() + Send + Sync + 'static) -> Result<Self> {
        let options = DispatcherQueueOptions {
            dwSize: size_of::<DispatcherQueueOptions>() as u32,
            threadType: DQTYPE_THREAD_CURRENT,
            apartmentType: DQTAT_COM_NONE,
        };
        // SAFETY: the options are complete, and the queue is kept for as long as something uses it. The interface that
        // is asked for by its id is owned by `interop`.
        unsafe {
            RoInitialize(RO_INIT_SINGLETHREADED)?;
            let queue = CreateDispatcherQueueController(options)?;
            let statics = factory::<DisplayInformation, IInspectable>()?;
            let mut interop = std::ptr::null_mut();
            statics.query(&INTEROP, &mut interop).ok()?;
            let interop = IUnknown::from_raw(interop);
            Ok(Self { interop, on_change: Arc::new(on_change), displays: Vec::new(), _queue: queue })
        }
    }

    // Only the ones that a window is on.
    pub fn follow(&mut self, monitors: &[HMONITOR]) {
        self.displays.retain(|display| monitors.contains(&display.monitor));
        for &monitor in monitors {
            if self.displays.iter().any(|display| display.monitor == monitor) {
                continue;
            }
            match self.display(monitor) {
                Ok(display) => self.displays.push(display),
                Err(error) => log::info!("a display doesn't tell when it changes: {error:#}"),
            }
        }
    }

    fn display(&self, monitor: HMONITOR) -> Result<Display> {
        let mut information = std::ptr::null_mut();
        // SAFETY: `interop` was asked for by the id of the interface that this table belongs to, and the result is
        // owned by `information`.
        let information = unsafe {
            let table = *self.interop.as_raw().cast::<*const InteropVtbl>();
            let get = (*table).get_for_monitor;
            get(self.interop.as_raw(), monitor, &DisplayInformation::IID, &mut information).ok()?;
            DisplayInformation::from_raw(information)
        };
        let on_change = self.on_change.clone();
        let token = information.AdvancedColorInfoChanged(&TypedEventHandler::new(move |_, _| {
            on_change();
            Ok(())
        }))?;
        Ok(Display { monitor, information, token })
    }
}
