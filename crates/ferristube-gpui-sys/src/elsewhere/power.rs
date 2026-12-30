use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::thread::Builder;
use std::time::Duration;

use anyhow::{Context, Result};
use futures::channel::mpsc::{UnboundedReceiver, unbounded};

use crate::is_on_battery;

const INTERVAL: Duration = Duration::from_secs(10);

// Tells whether the computer runs on its battery, first now and then with each change. Ends with this.
pub struct BatteryWatch {
    _is_alive: Sender<()>,
}

impl BatteryWatch {
    pub fn start() -> Result<(Self, UnboundedReceiver<bool>)> {
        let (is_alive, end) = channel();
        let (sender, changes) = unbounded();
        let look = move || {
            let mut last = None;
            loop {
                let now = is_on_battery();
                if last.replace(now) != Some(now) && sender.unbounded_send(now).is_err() {
                    break;
                }
                if end.recv_timeout(INTERVAL) != Err(RecvTimeoutError::Timeout) {
                    break;
                }
            }
        };
        Builder::new().name("battery".into()).spawn(look).context("listening for the battery")?;
        Ok((Self { _is_alive: is_alive }, changes))
    }
}
