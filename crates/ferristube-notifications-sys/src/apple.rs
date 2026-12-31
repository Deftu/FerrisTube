// The delegate is adapted from GPUI (Apache-2.0, Zed Industries).

#[cfg(target_os = "macos")]
mod delegate;
#[cfg(target_os = "ios")]
mod pressed;

use std::sync::mpsc::{Receiver, Sender as Orders, channel};
use std::thread::{JoinHandle, spawn};

use block2::RcBlock;
use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::Bool;
use objc2_foundation::{NSArray, NSBundle, NSError, NSString, NSURL};
use objc2_user_notifications::{
    UNAuthorizationOptions, UNMutableNotificationContent, UNNotificationAttachment, UNNotificationRequest,
    UNNotificationSound, UNUserNotificationCenter,
};

#[cfg(target_os = "macos")]
use self::delegate::Listener;
#[cfg(target_os = "ios")]
use self::pressed::Listener;
use crate::{Notification, Sender};

// The system can take a while to answer, so all of it happens on a thread of its own, in order.
pub struct Center {
    orders: Orders<Order>,
    thread: JoinHandle<()>,
}

enum Order {
    Register,
    Show(Notification),
    Clear,
}

struct Worker {
    center: Retained<UNUserNotificationCenter>,
    _listener: Listener,
}

impl Center {
    // Outside of an app bundle, the system ends a program that asks for this.
    pub const IS_SUPPORTED: bool = true;

    // With the IDs of those that are clicked.
    pub fn start() -> (Self, UnboundedReceiver<String>) {
        let (orders, received) = channel();
        let (clicks, clicked) = unbounded();
        let thread = spawn(move || run(clicks, &received));
        (Self { orders, thread }, clicked)
    }

    fn order(&self, order: Order) {
        if self.orders.send(order).is_err() {
            log::warn!("the thread for notifications has stopped");
        }
    }

    // Goes before the first one that shows. The name and the icon are those of the app bundle.
    pub fn register(&self, _: Sender) {
        self.order(Order::Register);
    }

    pub fn unregister(&self) {
        self.clear();
    }

    pub fn show(&self, notification: Notification) {
        self.order(Order::Show(notification));
    }

    // Removes all of them from the system's list.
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

fn run(clicks: UnboundedSender<String>, orders: &Receiver<Order>) {
    if NSBundle::mainBundle().bundleIdentifier().is_none() {
        log::warn!("there are no notifications, because this doesn't run from an app bundle");
        orders.iter().for_each(drop);
        return;
    }
    let worker = autoreleasepool(|_| Worker::new(clicks));
    for order in orders {
        autoreleasepool(|_| match order {
            Order::Register => worker.ask(),
            Order::Show(notification) => worker.show(&notification),
            Order::Clear => {
                worker.center.removeAllPendingNotificationRequests();
                worker.center.removeAllDeliveredNotifications();
            }
        });
    }
}

impl Worker {
    fn new(clicks: UnboundedSender<String>) -> Self {
        let center = UNUserNotificationCenter::currentNotificationCenter();
        let listener = Listener::new(clicks, &center);
        Self { center, _listener: listener }
    }

    // The system asks the person once, and remembers the answer.
    fn ask(&self) {
        let answered = RcBlock::new(|is_allowed: Bool, error: *mut NSError| {
            if !is_allowed.as_bool() {
                log::info!("notifications aren't allowed: {}", reason(error));
            }
        });
        let wanted = UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound;
        self.center.requestAuthorizationWithOptions_completionHandler(wanted, &answered);
    }

    fn show(&self, notification: &Notification) {
        let content = UNMutableNotificationContent::new();
        content.setTitle(&NSString::from_str(&notification.title));
        if let Some(text) = &notification.text {
            content.setBody(&NSString::from_str(text));
        }
        if !notification.is_silent {
            content.setSound(Some(&UNNotificationSound::defaultSound()));
        }
        // There is only room for one.
        if let Some(picture) = notification.picture.as_ref().or(notification.avatar.as_ref()) {
            let address = NSURL::fileURLWithPath(&NSString::from_str(&picture.to_string_lossy()));
            // SAFETY: there are no options whose types could be wrong.
            let attachment = unsafe {
                UNNotificationAttachment::attachmentWithIdentifier_URL_options_error(
                    &NSString::from_str("picture"),
                    &address,
                    None,
                )
            };
            match attachment {
                Ok(attachment) => content.setAttachments(&NSArray::from_retained_slice(&[attachment])),
                Err(error) => log::warn!("a notification has no picture: {}", error.localizedDescription()),
            }
        }
        let id = NSString::from_str(&notification.id);
        let request = UNNotificationRequest::requestWithIdentifier_content_trigger(&id, &content, None);
        let shown = RcBlock::new(|error: *mut NSError| {
            if !error.is_null() {
                log::warn!("a notification didn't show: {}", reason(error));
            }
        });
        self.center.addNotificationRequest_withCompletionHandler(&request, Some(&shown));
    }
}

fn reason(error: *mut NSError) -> String {
    // SAFETY: the system passes an error that lives until the call is over, or nothing.
    unsafe { error.as_ref() }.map_or_else(String::new, |error| error.localizedDescription().to_string())
}
