#[cfg(not(target_os = "ios"))]
use std::path::PathBuf;
#[cfg(target_os = "android")]
use std::sync::{Mutex, Once, PoisonError};

#[cfg(not(target_os = "ios"))]
use anyhow::Result;
#[cfg(target_os = "android")]
use anyhow::anyhow;
#[cfg(target_os = "android")]
use ferristube_android_sys::{Topic, call_static, listen};
#[cfg(not(target_os = "ios"))]
use futures::channel::oneshot::{Receiver, channel};

#[cfg(target_os = "ios")]
pub use crate::ios::pick_file;

#[cfg(not(target_os = "ios"))]
type Picked = Result<Option<PathBuf>>;

#[cfg(target_os = "android")]
static ASKED: Mutex<Option<futures::channel::oneshot::Sender<Picked>>> = Mutex::new(None);

// Shows the phone's own file picker for an extension. The answer is a copy in the app's cache, which whoever asked removes
// after reading it, or nothing if the person changed their mind. The words of an error are for them.
#[cfg(target_os = "android")]
pub fn pick_file() -> Receiver<Picked> {
    static LISTENS: Once = Once::new();
    LISTENS.call_once(|| {
        listen(Topic::Picked, |event| {
            answer(match event.number {
                0 => Ok(None),
                1 => Ok(Some(event.text.into())),
                _ => Err(anyhow!(event.text)),
            });
        });
    });
    answer(Ok(None));
    let (sender, receiver) = channel();
    *ASKED.lock().unwrap_or_else(PoisonError::into_inner) = Some(sender);
    if let Err(error) = call_static("Files", "pick", &[]) {
        log::warn!("the file picker: {error:#}");
        answer(Err(anyhow!("The file picker didn't open.")));
    }
    receiver
}

#[cfg(target_os = "android")]
fn answer(picked: Picked) {
    if let Some(asked) = ASKED.lock().unwrap_or_else(PoisonError::into_inner).take() {
        let _ = asked.send(picked);
    }
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn pick_file() -> Receiver<Picked> {
    let (sender, receiver) = channel();
    let _ = sender.send(Ok(None));
    receiver
}
