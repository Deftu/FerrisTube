use std::mem::forget;
use std::sync::LazyLock;

use libloading::Library;

// FFmpeg loads them by itself when VA-API is first used. Some builds of it end the whole program if one is missing.
const LIBRARIES: [&str; 3] = ["libva.so.2", "libva-drm.so.2", "libdrm.so.2"];

static IS_THERE: LazyLock<bool> = LazyLock::new(|| LIBRARIES.into_iter().all(load));

// Whether FFmpeg can be asked for VA-API. Computers without drivers for videos don't always have it.
pub fn is_there() -> bool {
    *IS_THERE
}

fn load(name: &str) -> bool {
    // SAFETY: these are the system's own libraries, and nothing has to be done before or after they're loaded.
    match unsafe { Library::new(name) } {
        Ok(library) => {
            // It stays, so that FFmpeg finds the same one.
            forget(library);
            true
        }
        Err(error) => {
            log::warn!("videos are decoded without VA-API: {error}");
            false
        }
    }
}
