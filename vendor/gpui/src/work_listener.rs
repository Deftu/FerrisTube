// Added for FerrisTube. See PATCHES.md.
use std::sync::OnceLock;

static LISTENER: OnceLock<fn(bool)> = OnceLock::new();

/// Called with `true` when the app begins an update that isn't inside of another one, and with `false` when that is over,
/// so that another thread can notice one that never ends. Runs for each event and frame.
pub fn set_work_listener(listener: fn(bool)) {
    LISTENER.set(listener).ok();
}

#[inline]
pub(crate) fn tell(begins: bool) {
    if let Some(listener) = LISTENER.get() {
        listener(begins);
    }
}
