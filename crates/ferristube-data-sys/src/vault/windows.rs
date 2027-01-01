use std::ptr::null_mut;
use std::slice::from_raw_parts;

use anyhow::{Context, Result};
use windows::Win32::Foundation::ERROR_NOT_FOUND;
use windows::Win32::Security::Credentials::{CRED_TYPE_GENERIC, CREDENTIALW, CredDeleteW, CredEnumerateW, CredFree};
use windows::core::{Error, HSTRING, PCWSTR};

pub const SERVICE: &str = "ferristube";

struct Found(*mut *mut CREDENTIALW);

impl Drop for Found {
    fn drop(&mut self) {
        // SAFETY: `CredEnumerateW` allocated it, and this is the only owner.
        unsafe { CredFree(self.0.cast()) };
    }
}

pub fn count(service: &str) -> Result<usize> {
    Ok(names(service)?.len())
}

pub fn clear(service: &str) -> Result<()> {
    let mut first = None;
    for name in names(service)? {
        // SAFETY: the name ends with a zero and outlives the call.
        if let Err(error) = unsafe { CredDeleteW(&HSTRING::from(name), CRED_TYPE_GENERIC, None) }
            && !is_missing(&error)
        {
            first.get_or_insert(error);
        }
    }
    first.map_or(Ok(()), |error| Err(error).context("deleting a saved key"))
}

// Windows can only filter by how a name begins, and ours have the service at the end. So this goes through the names of
// all entries, and looks at nothing else of those that belong to others.
fn names(service: &str) -> Result<Vec<String>> {
    let (mut count, mut found) = (0, null_mut());
    // SAFETY: both pointers are valid for the call.
    if let Err(error) = unsafe { CredEnumerateW(PCWSTR::null(), None, &mut count, &mut found) } {
        return if is_missing(&error) { Ok(Vec::new()) } else { Err(error).context("looking for saved keys") };
    }
    let found = Found(found);
    // SAFETY: after a success it points to that many pointers, until it's freed.
    let entries = unsafe { from_raw_parts(found.0, count as usize) };
    let ending = format!(".{service}");
    let name = |&entry: &*mut CREDENTIALW| {
        // SAFETY: each entry and its texts are valid until the list is freed, and the texts end with a zero or are null.
        unsafe {
            let entry = &*entry;
            if entry.Type != CRED_TYPE_GENERIC || entry.UserName.is_null() {
                return None;
            }
            let target = entry.TargetName.to_string().ok()?;
            // What saves ours names each entry "user.service".
            let is_ours = target.strip_suffix(&ending)? == entry.UserName.to_string().ok()?;
            is_ours.then_some(target)
        }
    };
    Ok(entries.iter().filter_map(name).collect())
}

fn is_missing(error: &Error) -> bool {
    error.code() == ERROR_NOT_FOUND.to_hresult()
}
