use std::ffi::c_void;
use std::ptr;

use anyhow::{Context, Result};
use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Power::{
    DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS, HPOWERNOTIFY, POWERBROADCAST_SETTING, PowerSettingRegisterNotification,
    PowerSettingUnregisterNotification,
};
use windows::Win32::System::SystemServices::GUID_ACDC_POWER_SOURCE;
use windows::Win32::UI::WindowsAndMessaging::{DEVICE_NOTIFY_CALLBACK, PBT_POWERSETTINGCHANGE};

// Windows' numbers for this: 0 is the socket, 1 a battery, 2 a battery that only lasts a short while.
const PLUGGED_IN: u8 = 0;

// Tells whether the computer runs on its battery, first now and then with each change. Ends with this.
pub struct BatteryWatch {
    registration: HPOWERNOTIFY,
    sender: *mut UnboundedSender<bool>,
}

impl BatteryWatch {
    pub fn start() -> Result<(Self, UnboundedReceiver<bool>)> {
        let (sender, changes) = unbounded();
        let sender = Box::into_raw(Box::new(sender));
        let parameters = DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS { Callback: Some(on_change), Context: sender.cast() };
        let mut registration = ptr::null_mut();
        // SAFETY: Windows copies the parameters, and `sender` lives until the registration is over.
        let result = unsafe {
            PowerSettingRegisterNotification(
                &GUID_ACDC_POWER_SOURCE,
                DEVICE_NOTIFY_CALLBACK,
                HANDLE((&raw const parameters).cast_mut().cast()),
                &mut registration,
            )
        };
        if let Err(error) = result.ok() {
            // SAFETY: Windows didn't take it, so nothing else uses it.
            drop(unsafe { Box::from_raw(sender) });
            return Err(error).context("listening for the battery");
        }
        Ok((Self { registration: HPOWERNOTIFY(registration as isize), sender }, changes))
    }
}

impl Drop for BatteryWatch {
    fn drop(&mut self) {
        // SAFETY: the registration is ours, and Windows waits for a running call before this returns.
        let result = unsafe { PowerSettingUnregisterNotification(self.registration) };
        if result.is_ok() {
            // SAFETY: nothing calls back any more.
            drop(unsafe { Box::from_raw(self.sender) });
        }
    }
}

// On a thread of Windows' own.
unsafe extern "system" fn on_change(context: *const c_void, kind: u32, setting: *const c_void) -> u32 {
    if kind != PBT_POWERSETTINGCHANGE || setting.is_null() {
        return 0;
    }
    // SAFETY: with this kind, Windows passes a setting that lives until the call is over. The only one asked for
    // is a number, and its first byte is enough to tell the values apart.
    let source = unsafe { ptr::addr_of!((*setting.cast::<POWERBROADCAST_SETTING>()).Data).cast::<u8>().read() };
    // SAFETY: `BatteryWatch` keeps the sender alive for as long as it's registered.
    let sender = unsafe { &*context.cast::<UnboundedSender<bool>>() };
    let _ = sender.unbounded_send(source != PLUGGED_IN);
    0
}
