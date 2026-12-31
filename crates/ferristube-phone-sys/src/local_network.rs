#[cfg(target_os = "android")]
use ferristube_android_sys::Argument::Bool;
#[cfg(target_os = "android")]
use ferristube_android_sys::{Topic, call_static, listen};
#[cfg(not(target_os = "ios"))]
use futures::channel::mpsc::{UnboundedReceiver, unbounded};

#[cfg(target_os = "ios")]
pub use crate::ios::local_networks;

// Whether the phone is on a network of its surroundings, now and whenever that is another one. Mobile data isn't one.
#[cfg(target_os = "android")]
pub fn local_networks() -> UnboundedReceiver<bool> {
    let (tell, networks) = unbounded();
    let teller = tell.clone();
    listen(Topic::LocalNetwork, move |event| {
        let _ = teller.unbounded_send(event.number != 0);
    });
    if let Err(error) = call_static("LocalNetwork", "watch", &[]) {
        log::warn!("the phone doesn't say whether it's on Wi-Fi: {error:#}");
        let _ = tell.unbounded_send(true);
    }
    networks
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn local_networks() -> UnboundedReceiver<bool> {
    let (tell, networks) = unbounded();
    let _ = tell.unbounded_send(true);
    networks
}

// As long as it's kept, the phone also hears what devices around it say to everybody. That costs battery.
pub struct Hearing(());

impl Hearing {
    pub fn start() -> Self {
        hear(true);
        Self(())
    }
}

impl Drop for Hearing {
    fn drop(&mut self) {
        hear(false);
    }
}

#[cfg(target_os = "android")]
fn hear(is_wanted: bool) {
    if let Err(error) = call_static("LocalNetwork", "hear", &[Bool(is_wanted)]) {
        log::warn!("the phone's Wi-Fi: {error:#}");
    }
}

#[cfg(not(target_os = "android"))]
fn hear(_: bool) {}
