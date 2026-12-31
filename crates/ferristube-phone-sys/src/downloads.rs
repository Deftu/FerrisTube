// What the system shows while something downloads. It also keeps the app running when nobody sees it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DownloadNotice {
    pub title: String,
    pub text: String,
    // Nothing until it's known.
    pub percent: Option<u8>,
    // False while it only waits for a connection.
    pub is_busy: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DownloadPress {
    Open,
    Pause,
    // The system doesn't keep the app running any longer.
    Stopped,
}

#[cfg(target_os = "android")]
mod system {
    use anyhow::Result;
    use ferristube_android_sys::Argument::{Bool, Int, Text};
    use ferristube_android_sys::{Topic, call_static, listen};
    use futures::channel::mpsc::{UnboundedReceiver, unbounded};

    use super::{DownloadNotice, DownloadPress};

    const DOWNLOADS: &str = "Downloads";

    pub fn download_presses() -> UnboundedReceiver<DownloadPress> {
        let (tell, presses) = unbounded();
        listen(Topic::Downloads, move |event| {
            let press = match &*event.text {
                "open-downloads" => DownloadPress::Open,
                "pause" => DownloadPress::Pause,
                "stopped" => DownloadPress::Stopped,
                _ => return,
            };
            let _ = tell.unbounded_send(press);
        });
        presses
    }

    // Has to be called first while the person sees the app. Nothing takes it away.
    pub fn show_downloads(notice: Option<&DownloadNotice>) {
        warn(match notice {
            Some(DownloadNotice { title, text, percent, is_busy }) => {
                let percent = Int(percent.map_or(-1, i32::from));
                call_static(DOWNLOADS, "show", &[Text(title), Text(text), percent, Bool(*is_busy)])
            }
            None => call_static(DOWNLOADS, "end", &[]),
        });
    }

    pub fn tell_downloaded(title: &str, text: &str) {
        warn(call_static(DOWNLOADS, "tellDone", &[Text(title), Text(text)]));
    }

    pub fn forget_downloaded() {
        warn(call_static(DOWNLOADS, "forgetDone", &[]));
    }

    // Android only asks twice, and then never again.
    pub fn ask_for_notifications() {
        warn(call_static("Notices", "ask", &[]));
    }

    fn warn(result: Result<()>) {
        if let Err(error) = result {
            log::warn!("the notification of the downloads: {error:#}");
        }
    }
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
mod system {
    use futures::channel::mpsc::{UnboundedReceiver, unbounded};

    use super::{DownloadNotice, DownloadPress};

    pub fn download_presses() -> UnboundedReceiver<DownloadPress> {
        unbounded().1
    }

    pub fn show_downloads(_: Option<&DownloadNotice>) {}

    pub fn tell_downloaded(_: &str, _: &str) {}

    pub fn forget_downloaded() {}

    pub fn ask_for_notifications() {}
}

#[cfg(target_os = "ios")]
use crate::ios as system;

pub use system::{ask_for_notifications, download_presses, forget_downloaded, show_downloads, tell_downloaded};
