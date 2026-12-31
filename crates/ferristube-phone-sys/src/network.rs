#[cfg(target_os = "android")]
use ferristube_android_sys::{Topic, call_static, listen};
#[cfg(not(target_os = "ios"))]
use futures::channel::mpsc::{UnboundedReceiver, unbounded};

#[cfg(target_os = "ios")]
pub use crate::ios::networks;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Network {
    None,
    // Mobile data, or somebody else's shared through Wi-Fi.
    CostsMoney,
    Free,
}

// What the phone is connected to, now and after each change.
#[cfg(target_os = "android")]
pub fn networks() -> UnboundedReceiver<Network> {
    let (tell, networks) = unbounded();
    let teller = tell.clone();
    listen(Topic::Network, move |event| {
        let _ = teller.unbounded_send(match event.number {
            0 => Network::None,
            1 => Network::CostsMoney,
            _ => Network::Free,
        });
    });
    if let Err(error) = call_static("Network", "watch", &[]) {
        log::warn!("the phone doesn't say what it's connected to: {error:#}");
        // Waiting for Wi-Fi would never end.
        let _ = tell.unbounded_send(Network::Free);
    }
    networks
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn networks() -> UnboundedReceiver<Network> {
    let (tell, networks) = unbounded();
    let _ = tell.unbounded_send(Network::Free);
    networks
}
