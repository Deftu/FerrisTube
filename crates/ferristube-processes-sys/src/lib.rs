#[cfg(target_os = "android")]
mod android;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

use std::thread::{Builder, sleep};
use std::time::Duration;

use futures::channel::mpsc::{UnboundedReceiver, unbounded};

#[cfg(target_os = "android")]
use android::is_running;
#[cfg(target_os = "linux")]
use linux::is_running;
#[cfg(target_os = "macos")]
use macos::is_running;
#[cfg(windows)]
use windows::is_running;

#[cfg(target_os = "android")]
pub use android::IS_SUPPORTED;
#[cfg(target_os = "linux")]
pub use linux::IS_SUPPORTED;
#[cfg(target_os = "macos")]
pub use macos::IS_SUPPORTED;
#[cfg(windows)]
pub use windows::IS_SUPPORTED;

const INTERVAL: Duration = Duration::from_secs(3);

// Tells whether a program with one of these file names runs, right away and whenever that changes. Dropping the
// receiver ends it.
pub fn watch(names: &'static [&'static str]) -> UnboundedReceiver<bool> {
    let (sender, receiver) = unbounded();
    let look = move || {
        let mut last = None;
        while !sender.is_closed() {
            match is_running(names) {
                Ok(is_running) if last != Some(is_running) => {
                    last = Some(is_running);
                    // Nobody listens any more, which ends the loop.
                    let _ = sender.unbounded_send(is_running);
                }
                Ok(_) => {}
                Err(error) => log::warn!("couldn't look which programs run: {error:#}"),
            }
            sleep(INTERVAL);
        }
    };
    if let Err(error) = Builder::new().name("programs".into()).spawn(look) {
        log::warn!("starting the thread that looks for programs: {error}");
    }
    receiver
}
