use std::ffi::OsStr;
use std::fs::{copy, create_dir_all, read_dir, remove_file, rename};
use std::path::{Path, PathBuf};
use std::sync::mpsc::channel;

use anyhow::{Context, Result, anyhow, bail};
use block2::RcBlock;
use objc2_foundation::{NSData, NSSearchPathDirectory, NSString};
use objc2_photos::{
    PHAccessLevel, PHAssetCreationRequest, PHAssetResourceCreationOptions, PHAssetResourceType, PHAuthorizationStatus,
    PHPhotoLibrary,
};

use super::{file_address, system_folder};

// Of a copy that isn't whole yet.
const UNFINISHED: &str = "unfinished";

// A PNG, among the phone's own pictures. The first time, iOS asks the person, and this waits for the answer.
pub fn save_picture(name: &str, png: &[u8]) -> Result<()> {
    let png = NSData::with_bytes(png);
    add(name, move |request, options| {
        // SAFETY: it's called while a change goes on, as it has to be.
        unsafe { request.addResourceWithType_data_options(PHAssetResourceType::Photo, &png, Some(options)) };
    })
}

// Photos only takes videos that iPhones record too, and no sound alone. Everything else goes into the app's folder in
// Files.
pub fn save_to_gallery(file: &Path, name: &str, is_video: bool) -> Result<&'static str> {
    if is_video {
        let address = file_address(file)?;
        let added = add(name, move |request, options| {
            // SAFETY: it's called while a change goes on, as it has to be.
            unsafe { request.addResourceWithType_fileURL_options(PHAssetResourceType::Video, &address, Some(options)) };
        });
        match added {
            Ok(()) => return Ok("Photos"),
            Err(error) => log::info!("a video goes to Files instead of Photos: {error:#}"),
        }
    }
    let folder = system_folder(NSSearchPathDirectory::DocumentDirectory)?;
    create_dir_all(&folder)?;
    let unfinished = folder.join(format!("{name}.{UNFINISHED}"));
    let place = free_place(&folder, name);
    if let Err(error) = copy(file, &unfinished).and_then(|_| rename(&unfinished, &place)) {
        let _ = remove_file(&unfinished);
        return Err(error).context("saving the file for the Files app");
    }
    Ok("Files")
}

pub fn tidy_gallery() -> Result<()> {
    let folder = system_folder(NSSearchPathDirectory::DocumentDirectory)?;
    if !folder.exists() {
        return Ok(());
    }
    for entry in read_dir(folder)? {
        let path = entry?.path();
        if path.extension() == Some(OsStr::new(UNFINISHED)) {
            remove_file(path)?;
        }
    }
    Ok(())
}

fn free_place(folder: &Path, name: &str) -> PathBuf {
    let (stem, ending) = name.rsplit_once('.').unwrap_or((name, ""));
    let mut place = folder.join(name);
    for count in 2.. {
        if !place.exists() {
            break;
        }
        place = folder.join(format!("{stem} ({count}).{ending}"));
    }
    place
}

fn add(name: &str, fill: impl Fn(&PHAssetCreationRequest, &PHAssetResourceCreationOptions) + 'static) -> Result<()> {
    if !may_add()? {
        bail!("the person doesn't let the app add to Photos");
    }
    let name = NSString::from_str(name);
    let change = RcBlock::new(move || {
        // SAFETY: the library calls this while a change goes on, which the request needs. The options are new.
        unsafe {
            let options = PHAssetResourceCreationOptions::new();
            options.setOriginalFilename(Some(&name));
            fill(&PHAssetCreationRequest::creationRequestForAsset(), &options);
        }
    });
    // SAFETY: the block is valid until the call is over, by when it has run. It holds only what never changes, so it
    // doesn't matter that it runs on another thread.
    unsafe { PHPhotoLibrary::sharedPhotoLibrary().performChangesAndWait_error(RcBlock::as_ptr(&change)) }
        .map_err(|error| anyhow!("Photos didn't take it: {}", error.localizedDescription()))
}

// Only for adding, so iOS never offers the app the person's own pictures.
fn may_add() -> Result<bool> {
    let level = PHAccessLevel::AddOnly;
    // SAFETY: it has no conditions.
    let mut status = unsafe { PHPhotoLibrary::authorizationStatusForAccessLevel(level) };
    if status == PHAuthorizationStatus::NotDetermined {
        let (tell, answer) = channel();
        let answered = RcBlock::new(move |status: PHAuthorizationStatus| {
            let _ = tell.send(status);
        });
        // SAFETY: the block can run on any thread.
        unsafe { PHPhotoLibrary::requestAuthorizationForAccessLevel_handler(level, &answered) };
        status = answer.recv().context("iOS didn't ask about Photos")?;
    }
    Ok(matches!(status, PHAuthorizationStatus::Authorized | PHAuthorizationStatus::Limited))
}
