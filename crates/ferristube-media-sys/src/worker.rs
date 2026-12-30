use std::path::PathBuf;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread::Builder;
use std::time::Duration;

use anyhow::{Context, Result};
use futures::channel::mpsc::{UnboundedReceiver, unbounded};
use raw_window_handle::HasWindowHandle;

#[cfg(target_os = "android")]
use crate::android::Session;
#[cfg(target_os = "linux")]
use crate::linux::Session;
#[cfg(windows)]
use crate::windows::Session;
use crate::{Media, Picture, Press};

// The program is about to end.
const PATIENCE: Duration = Duration::from_secs(1);

pub enum Order {
    Show(Media),
    ShowPicture(Option<Picture>),
    Clear,
}

// What plays, among the system's media controls. The system can take a while to answer, so all of it happens on a
// thread of its own, in order. Dropping this waits for the end of it.
pub struct Controls {
    // Nothing once it's over.
    orders: Option<Sender<Order>>,
    end: Receiver<()>,
}

impl Controls {
    pub const IS_SUPPORTED: bool = true;

    // Only Windows needs the window. `folder` is for pictures, where the system wants them as files. It's emptied.
    pub fn start(window: Option<&dyn HasWindowHandle>, folder: PathBuf) -> Result<(Self, UnboundedReceiver<Press>)> {
        let session = Session::new(window, folder)?;
        let (orders, received) = channel();
        let (presses, pressed) = unbounded();
        let (ended, end) = channel::<()>();
        Builder::new()
            .name("media".into())
            .spawn(move || {
                let _ended = ended;
                if let Err(error) = session.run(&received, &presses) {
                    log::warn!("the system's media controls don't show what plays: {error:#}");
                }
            })
            .context("the thread for the media controls")?;
        Ok((Self { orders: Some(orders), end }, pressed))
    }

    pub fn show(&self, media: Media) {
        self.order(Order::Show(media));
    }

    pub fn show_picture(&self, picture: Option<Picture>) {
        self.order(Order::ShowPicture(picture));
    }

    // Takes it away from there, and leaves the media keys to others until something shows again.
    pub fn clear(&self) {
        self.order(Order::Clear);
    }

    // The thread has said why, if it's gone.
    fn order(&self, order: Order) {
        if let Some(orders) = &self.orders {
            let _ = orders.send(order);
        }
    }
}

impl Drop for Controls {
    fn drop(&mut self) {
        self.orders = None;
        if self.end.recv_timeout(PATIENCE) == Err(RecvTimeoutError::Timeout) {
            log::warn!("the system hasn't let go of the media controls yet");
        }
    }
}
