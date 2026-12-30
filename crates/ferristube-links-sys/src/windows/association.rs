use anyhow::{Context, Result};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CLSCTX_LOCAL_SERVER, CoCreateInstance};
use windows::Win32::UI::Shell::{
    AL_EFFECTIVE, AT_URLPROTOCOL, ApplicationActivationManager, ApplicationAssociationRegistration,
    IApplicationActivationManager, IApplicationAssociationRegistration, IShellItem, IShellItemArray,
    SHCNE_ASSOCCHANGED, SHCNF_DWORD, SHCNF_FLUSH, SHChangeNotify, SHCreateItemFromParsingName,
    SHCreateShellItemArrayFromShellItem, SHLoadIndirectString, ShellExecuteW,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{HSTRING, PCWSTR};

use super::com::{Com, take};

pub fn default_id(scheme: &str) -> Result<String> {
    let _com = Com::start();
    // SAFETY: COM runs on this thread, and the string is ours to free.
    unsafe {
        let registration: IApplicationAssociationRegistration =
            CoCreateInstance(&ApplicationAssociationRegistration, None, CLSCTX_INPROC_SERVER)?;
        let id = registration.QueryCurrentDefault(&HSTRING::from(scheme), AT_URLPROTOCOL, AL_EFFECTIVE)?;
        take(id).context("no default browser")
    }
}

pub fn announce_change() {
    // SAFETY: this event has no items.
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_DWORD | SHCNF_FLUSH, None, None) };
}

pub fn activate(app: &str, link: &str) -> Result<()> {
    let _com = Com::start();
    // SAFETY: COM runs on this thread, and the strings outlive the calls that use them.
    unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(link), None)?;
        let items: IShellItemArray = SHCreateShellItemArrayFromShellItem(&item)?;
        let apps: IApplicationActivationManager =
            CoCreateInstance(&ApplicationActivationManager, None, CLSCTX_LOCAL_SERVER)?;
        apps.ActivateForProtocol(&HSTRING::from(app), &items)?;
    }
    Ok(())
}

pub fn open_page(address: &str) -> Result<()> {
    let _com = Com::start();
    // SAFETY: the string outlives the call.
    let result = unsafe {
        ShellExecuteW(None, PCWSTR::null(), &HSTRING::from(address), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL)
    };
    // By its documentation, anything up to 32 is an error.
    anyhow::ensure!(result.0 as usize > 32, "Windows didn't open {address}");
    Ok(())
}

// Apps from the Microsoft Store give their name as "@{a place in their files}".
pub fn readable(name: String) -> Option<String> {
    if !name.starts_with('@') {
        return Some(name).filter(|name| !name.is_empty());
    }
    let mut buffer = [0; 256];
    // SAFETY: the string and the buffer outlive the call, which ends the text with a null.
    unsafe { SHLoadIndirectString(&HSTRING::from(name), &mut buffer, None).ok()? };
    let end = buffer.iter().position(|unit| *unit == 0)?;
    Some(String::from_utf16_lossy(&buffer[..end])).filter(|name| !name.is_empty())
}
