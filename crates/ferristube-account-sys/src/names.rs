use std::ptr::null_mut;
use std::slice::from_raw_parts;

use anyhow::{Context, Result};
use windows::Win32::Foundation::ERROR_NOT_FOUND;
use windows::Win32::Security::Credentials::{CREDENTIALW, CredEnumerateW, CredFree};
use windows::core::HSTRING;

struct Found(*mut *mut CREDENTIALW);

impl Drop for Found {
    fn drop(&mut self) {
        // SAFETY: `CredEnumerateW` allocated it, and this is the only owner.
        unsafe { CredFree(self.0.cast()) };
    }
}

// Credential Manager only has one name for each entry, which `keyring` puts together as "user.service".
pub fn names(prefix: &str, service: &str) -> Result<Vec<String>> {
    let (mut count, mut found) = (0, null_mut());
    // SAFETY: both pointers are valid for the call, and the filter ends with a zero.
    if let Err(error) = unsafe { CredEnumerateW(&HSTRING::from(format!("{prefix}*")), None, &mut count, &mut found) } {
        return if error.code() == ERROR_NOT_FOUND.to_hresult() {
            Ok(Vec::new())
        } else {
            Err(error).context("looking through the saved keys")
        };
    }
    let found = Found(found);
    // SAFETY: after a success it points to that many pointers, until it's freed.
    let entries = unsafe { from_raw_parts(found.0, count as usize) };
    let ending = format!(".{service}");
    let name = |&entry: &*mut CREDENTIALW| {
        // SAFETY: each entry and its name are valid until the list is freed, and the name ends with a zero.
        let target = unsafe { (*entry).TargetName.to_string() }.ok()?;
        Some(target.strip_suffix(&ending)?.to_owned()).filter(|name| name.starts_with(prefix))
    };
    Ok(entries.iter().filter_map(name).collect())
}
