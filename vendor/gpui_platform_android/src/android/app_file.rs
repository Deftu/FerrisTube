use super::host;
use anyhow::{Context as _, Result, ensure};
use std::{
    ffi::CString,
    fs::File,
    os::fd::{FromRawFd as _, OwnedFd},
};

/// A file inside of the APK, which is a part of the APK itself.
pub struct AppFile {
    /// The APK.
    pub file: File,
    /// Where the file starts in it.
    pub offset: i64,
    /// How long it is.
    pub length: i64,
}

/// Opens a file of the APK's `assets` folder, which has to be stored there without compression.
pub fn open_app_file(name: &str) -> Result<AppFile> {
    let name = CString::new(name).context("a file name can't have a NUL")?;
    host::with_asset_manager(|manager| {
        // SAFETY: the manager is valid during this call, and the name is NUL-terminated.
        let asset = unsafe {
            ndk_sys::AAssetManager_open(manager, name.as_ptr(), ndk_sys::AASSET_MODE_UNKNOWN as std::ffi::c_int)
        };
        ensure!(!asset.is_null(), "the APK has no file {name:?}");
        let (mut offset, mut length) = (0, 0);
        // SAFETY: the asset was just opened, and both numbers outlive the call. It's closed once.
        let descriptor = unsafe {
            let descriptor = ndk_sys::AAsset_openFileDescriptor64(asset, &mut offset, &mut length);
            ndk_sys::AAsset_close(asset);
            descriptor
        };
        ensure!(descriptor >= 0, "{name:?} is compressed in the APK");
        // SAFETY: the descriptor is new and belongs to us.
        let file = File::from(unsafe { OwnedFd::from_raw_fd(descriptor) });
        Ok(AppFile { file, offset, length })
    })?
}
