use std::fs::{create_dir_all, write};
use std::path::PathBuf;
use std::ptr::{NonNull, null, null_mut};
use std::sync::mpsc::Receiver;

use anyhow::{Context, Result, bail};
use ferristube_links_sys::Program;
use ferristube_sign_in_page::{SignIn, SignInPage};
use objc2_core_foundation::{CFArray, CFData, CFDictionary, CFRetained, CFString, CFType, kCFBooleanTrue};
use objc2_foundation::NSHomeDirectory;
use objc2_security::{
    SecCopyErrorMessageString, SecItemAdd, SecItemCopyMatching, SecItemDelete, SecItemUpdate, errSecDuplicateItem,
    errSecItemNotFound, errSecSuccess, kSecAttrAccessible, kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly,
    kSecAttrAccount, kSecAttrService, kSecClass, kSecClassGenericPassword, kSecMatchLimit, kSecMatchLimitAll,
    kSecReturnAttributes, kSecReturnData, kSecValueData,
};
use parking_lot::Mutex;

const SERVICE: &str = "FerrisTube";
const MARK: &str = "Library/Application Support/FerrisTube/keychain-in-use";

static IS_OURS: Mutex<bool> = Mutex::new(false);

type Entry = CFDictionary<CFString, CFType>;

pub fn load(name: &str) -> Result<Option<Vec<u8>>> {
    forget_last_install()?;
    let (service, name) = (CFString::from_str(SERVICE), CFString::from_str(name));
    // SAFETY: they are constants of the frameworks.
    let query = unsafe {
        Entry::from_slices(
            &[kSecClass, kSecAttrService, kSecAttrAccount, kSecReturnData],
            &[kSecClassGenericPassword, &service, &name, yes()?],
        )
    };
    let Some(found) = find(&query).context("reading from the Keychain")? else { return Ok(None) };
    let secret = found.downcast_ref::<CFData>().context("the Keychain gave something else than a secret")?;
    Ok(Some(secret.to_vec()))
}

// It can be read once the phone was unlocked after a restart, also while it's locked again: videos go on then. It never
// goes to another device, neither through a backup nor through iCloud.
pub fn save(name: &str, secret: &[u8]) -> Result<()> {
    forget_last_install()?;
    let (service, name) = (CFString::from_str(SERVICE), CFString::from_str(name));
    let secret = CFData::from_bytes(secret);
    // SAFETY: they are constants of the frameworks, and each value has the type that the system documents for its key.
    unsafe {
        let access = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly;
        let new = Entry::from_slices(
            &[kSecClass, kSecAttrService, kSecAttrAccount, kSecAttrAccessible, kSecValueData],
            &[kSecClassGenericPassword, &service, &name, access, &secret],
        );
        let mut status = SecItemAdd(new.as_opaque(), null_mut());
        if status == errSecDuplicateItem {
            let changed = Entry::from_slices(&[kSecAttrAccessible, kSecValueData], &[access, &secret]);
            status = SecItemUpdate(entry(&service, Some(&name)).as_opaque(), changed.as_opaque());
        }
        check(status).context("saving in the Keychain")
    }
}

pub fn delete(name: &str) -> Result<()> {
    forget_last_install()?;
    remove(Some(name))
}

// Every secret whose name starts with this, for names that nobody knows any more.
pub fn delete_all(prefix: &str) -> Result<()> {
    forget_last_install()?;
    let service = CFString::from_str(SERVICE);
    // SAFETY: they are constants of the frameworks.
    let query = unsafe {
        Entry::from_slices(
            &[kSecClass, kSecAttrService, kSecMatchLimit, kSecReturnAttributes],
            &[kSecClassGenericPassword, &service, kSecMatchLimitAll, yes()?],
        )
    };
    let Some(found) = find(&query).context("looking through the Keychain")? else { return Ok(()) };
    let found = found.downcast::<CFArray>().ok().context("the Keychain gave something else than a list")?;
    // SAFETY: the system documents a list of dictionaries for this question, with text as their keys.
    let found = unsafe { CFRetained::cast_unchecked::<CFArray<Entry>>(found) };
    for entry in found.iter() {
        // SAFETY: it's a constant of the framework.
        let name = entry.get(unsafe { kSecAttrAccount });
        let name = name.and_then(|name| Some(name.downcast_ref::<CFString>()?.to_string()));
        if let Some(name) = name.filter(|name| name.starts_with(prefix)) {
            remove(Some(&name))?;
        }
    }
    Ok(())
}

// The Keychain outlives the app. Whoever deletes the app doesn't expect to be signed in when it's back.
fn forget_last_install() -> Result<()> {
    let mut is_ours = IS_OURS.lock();
    if *is_ours {
        return Ok(());
    }
    let mark = PathBuf::from(NSHomeDirectory().to_string()).join(MARK);
    if !mark.try_exists().context("looking whether the app is new here")? {
        remove(None).context("forgetting what an earlier install saved")?;
        create_dir_all(mark.parent().context("the app has no folder")?)?;
        write(&mark, "").context("remembering that the Keychain is in use")?;
    }
    *is_ours = true;
    Ok(())
}

// All of the app's without a name.
fn entry(service: &CFString, name: Option<&CFString>) -> CFRetained<Entry> {
    // SAFETY: they are constants of the frameworks.
    unsafe {
        match name {
            Some(name) => Entry::from_slices(
                &[kSecClass, kSecAttrService, kSecAttrAccount],
                &[kSecClassGenericPassword, service, name],
            ),
            None => Entry::from_slices(&[kSecClass, kSecAttrService], &[kSecClassGenericPassword, service]),
        }
    }
}

fn remove(name: Option<&str>) -> Result<()> {
    let name = name.map(CFString::from_str);
    let query = entry(&CFString::from_str(SERVICE), name.as_deref());
    // SAFETY: each value has the type that the system documents for its key.
    let status = unsafe { SecItemDelete(query.as_opaque()) };
    if status == errSecItemNotFound { Ok(()) } else { check(status).context("deleting from the Keychain") }
}

fn find(query: &Entry) -> Result<Option<CFRetained<CFType>>> {
    let mut found: *const CFType = null();
    // SAFETY: each value has the type that the system documents for its key, and the place for the answer is valid.
    let status = unsafe { SecItemCopyMatching(query.as_opaque(), &mut found) };
    if status == errSecItemNotFound {
        return Ok(None);
    }
    check(status)?;
    // SAFETY: after a success it's an object that belongs to the caller, or nothing.
    Ok(NonNull::new(found.cast_mut()).map(|found| unsafe { CFRetained::from_raw(found) }))
}

fn yes() -> Result<&'static CFType> {
    // SAFETY: it's a constant of the framework.
    let yes = unsafe { kCFBooleanTrue }.context("the system has no word for yes")?;
    Ok(yes)
}

fn check(status: i32) -> Result<()> {
    if status == errSecSuccess {
        return Ok(());
    }
    // SAFETY: the second one has to be null.
    let reason = unsafe { SecCopyErrorMessageString(status, null_mut()) };
    bail!("{} ({status})", reason.map(|reason| reason.to_string()).unwrap_or_default())
}

pub enum Order {
    Finish,
    Cancel,
}

pub fn sign_in_with(_: &Program, _: &SignInPage, _: &Receiver<Order>) -> Result<SignIn> {
    bail!("apps can't start browsers on a folder of their own on iOS")
}
