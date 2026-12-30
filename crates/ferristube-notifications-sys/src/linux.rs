use std::collections::VecDeque;
use std::sync::mpsc::{Receiver, Sender as Orders, channel};
use std::thread::{JoinHandle, spawn};

use anyhow::Result;
use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use notify_rust::{ActionResponse, Hint, Notification as Message, NotificationHandle, handle_action};

use crate::{Notification, Sender};

// By which the desktop finds what the person chose for the app's notifications.
const APP: &str = "dev.deftu.FerrisTube";
// What a click on the notification itself is called.
const CLICK: &str = "default";
const MOST: usize = 20;

// The desktop can take a while to answer, so all of it happens on a thread of its own, in order.
pub struct Center {
    orders: Orders<Order>,
    thread: JoinHandle<()>,
}

enum Order {
    Register(Sender),
    Show(Notification),
    Clear,
}

struct Worker {
    clicks: UnboundedSender<String>,
    sender: Option<Sender>,
    // The oldest first.
    shown: VecDeque<NotificationHandle>,
}

impl Center {
    pub const IS_SUPPORTED: bool = true;

    // With the IDs of those that are clicked.
    pub fn start() -> (Self, UnboundedReceiver<String>) {
        let (orders, received) = channel();
        let (clicks, clicked) = unbounded();
        let thread = spawn(move || Worker { clicks, sender: None, shown: VecDeque::new() }.run(&received));
        (Self { orders, thread }, clicked)
    }

    fn order(&self, order: Order) {
        if self.orders.send(order).is_err() {
            log::warn!("the thread for notifications has stopped");
        }
    }

    // Goes before the first one that shows.
    pub fn register(&self, sender: Sender) {
        self.order(Order::Register(sender));
    }

    pub fn unregister(&self) {
        self.clear();
    }

    pub fn show(&self, notification: Notification) {
        self.order(Order::Show(notification));
    }

    // Removes all of them from the desktop's list.
    pub fn clear(&self) {
        self.order(Order::Clear);
    }

    // Blocks until everything is done.
    pub fn close(self) {
        let Self { orders, thread } = self;
        drop(orders);
        if thread.join().is_err() {
            log::warn!("the thread for notifications panicked");
        }
    }
}

impl Worker {
    fn run(mut self, orders: &Receiver<Order>) {
        for order in orders {
            match order {
                Order::Register(sender) => self.sender = Some(sender),
                Order::Show(notification) => {
                    if let Err(error) = self.show(notification) {
                        log::warn!("notifications: {error:#}");
                    }
                }
                Order::Clear => self.shown.drain(..).for_each(NotificationHandle::close),
            }
        }
    }

    fn show(&mut self, notification: Notification) -> Result<()> {
        let mut message = Message::new();
        message.summary(&notification.title).action(CLICK, "Open").hint(Hint::DesktopEntry(APP.to_owned()));
        if let Some(sender) = &self.sender {
            message.appname(&sender.name).icon(&sender.icon.to_string_lossy());
        }
        if let Some(text) = &notification.text {
            message.body(&plain(text));
        }
        // There is only room for one.
        if let Some(picture) = notification.avatar.or(notification.picture) {
            message.image_path(&picture.to_string_lossy());
        }
        if notification.is_silent {
            message.hint(Hint::SuppressSound(true));
        }
        let shown = message.show()?;
        let (number, clicks, id) = (shown.id(), self.clicks.clone(), notification.id);
        // Ends when the notification does.
        spawn(move || {
            let listened = handle_action(number, |action| {
                if matches!(action, ActionResponse::Custom(CLICK)) {
                    let _ = clicks.unbounded_send(id);
                }
            });
            if let Err(error) = listened {
                log::warn!("a click on a notification won't be heard: {error}");
            }
        });
        if self.shown.len() == MOST {
            self.shown.pop_front();
        }
        self.shown.push_back(shown);
        Ok(())
    }
}

// Desktops read this text as simple HTML.
fn plain(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}
