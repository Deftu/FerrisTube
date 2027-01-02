// Added for FerrisTube. See PATCHES.md.
use futures::future::LocalBoxFuture;
use std::future::{Future, poll_fn};
use std::sync::OnceLock;

static LISTENER: OnceLock<fn(bool)> = OnceLock::new();

/// Called with `true` when the app begins an update that isn't inside of another one, and with `false` when that is over,
/// so that another thread can notice one that never ends. A task of the main thread counts too, each time it goes on. Runs
/// for each event and frame.
pub fn set_work_listener(listener: fn(bool)) {
    LISTENER.set(listener).ok();
}

#[inline]
pub(crate) fn tell(begins: bool) {
    if let Some(listener) = LISTENER.get() {
        listener(begins);
    }
}

// A task can also hang outside of an update.
pub(crate) fn watched<R>(mut task: LocalBoxFuture<'static, R>) -> impl Future<Output = R> {
    poll_fn(move |cx| {
        tell(true);
        let state = task.as_mut().poll(cx);
        tell(false);
        state
    })
}
