use anyhow::Result;
use ferristube_android_sys::Argument::{Bool, MaybeText, Text};
use ferristube_android_sys::{Topic, call_static, listen};
use futures::channel::mpsc::{UnboundedReceiver, unbounded};

use crate::{Notification, Sender};

const NOTICES: &str = "Notices";

pub struct Center;

impl Center {
    pub const IS_SUPPORTED: bool = true;

    // With the IDs of those that are pressed.
    pub fn start() -> (Self, UnboundedReceiver<String>) {
        let (presses, pressed) = unbounded();
        listen(Topic::Notification, move |event| {
            let _ = presses.unbounded_send(event.text);
        });
        (Self, pressed)
    }

    // Android shows the app's own name and icon. It only shows any once the person allows it, which this asks for.
    pub fn register(&self, _: Sender) {
        warn(call_static(NOTICES, "ask", &[]));
    }

    pub fn unregister(&self) {
        self.clear();
    }

    pub fn show(&self, notification: Notification) {
        let Notification { id, title, text, avatar, picture, is_silent } = notification;
        let (avatar, picture) = (avatar.as_deref().and_then(|file| file.to_str()), picture.as_deref());
        warn(call_static(
            NOTICES,
            "show",
            &[
                Text(&id),
                Text(&title),
                MaybeText(text.as_deref()),
                MaybeText(avatar),
                MaybeText(picture.and_then(|file| file.to_str())),
                Bool(is_silent),
            ],
        ));
    }

    // Removes all of them from the phone's list.
    pub fn clear(&self) {
        warn(call_static(NOTICES, "clear", &[]));
    }

    pub fn close(self) {}
}

fn warn(result: Result<()>) {
    if let Err(error) = result {
        log::warn!("notifications: {error:#}");
    }
}
