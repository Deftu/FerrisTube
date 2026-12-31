use ferristube_ios_sys::{Topic, listen};
use futures::channel::mpsc::UnboundedSender;
use objc2_user_notifications::UNUserNotificationCenter;

// An app has one delegate for all of its notifications, which has to be there before the app has started. So that isn't
// this crate's.
pub struct Listener;

impl Listener {
    pub fn new(clicks: UnboundedSender<String>, _: &UNUserNotificationCenter) -> Self {
        listen(Topic::Notification, move |id| {
            let _ = clicks.unbounded_send(id);
        });
        Self
    }
}
