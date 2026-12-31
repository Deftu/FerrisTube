mod keeper;
mod presses;

use std::cell::RefCell;

use block2::RcBlock;
use ferristube_ios_sys::{Topic, listen, on_main};
use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use objc2::MainThreadMarker;
use objc2::runtime::Bool;
use objc2_foundation::{NSArray, NSError, NSString};
use objc2_user_notifications::{
    UNAuthorizationOptions, UNMutableNotificationContent, UNNotificationRequest, UNUserNotificationCenter,
};
use parking_lot::Mutex;

use self::keeper::Keeper;
pub use self::presses::hear_presses;
use crate::{DownloadNotice, DownloadPress};

// The next one takes the place of the last.
const DONE: &str = "open-downloads";

static PRESSES: Mutex<Option<UnboundedSender<DownloadPress>>> = Mutex::new(None);

thread_local! {
    // Only on the main thread.
    static KEEPER: RefCell<Keeper> = const { RefCell::new(Keeper::NEW) };
}

fn tell(press: DownloadPress) {
    if let Some(presses) = &*PRESSES.lock() {
        let _ = presses.unbounded_send(press);
    }
}

fn with_keeper(run: impl FnOnce(&mut Keeper, MainThreadMarker) + Send + 'static) {
    // iOS wants an answer about time that is over before the call ends.
    match MainThreadMarker::new() {
        Some(main) => KEEPER.with_borrow_mut(|keeper| run(keeper, main)),
        None => on_main(|main| KEEPER.with_borrow_mut(|keeper| run(keeper, main))),
    }
}

pub fn download_presses() -> UnboundedReceiver<DownloadPress> {
    let (sender, presses) = unbounded();
    *PRESSES.lock() = Some(sender);
    listen(Topic::Downloads, |_| tell(DownloadPress::Open));
    presses
}

// Has to be called first while the person sees the app. From iOS 26 on, iOS shows it itself. Before, nothing shows, and
// iOS ends the app's work about half a minute after the person has left.
pub fn show_downloads(notice: Option<&DownloadNotice>) {
    let notice = notice.cloned();
    on_main(move |_| {
        with_keeper(move |keeper, main| match notice {
            // Nothing moves while it waits for a connection, and iOS takes the time away from whoever only waits.
            Some(notice) if notice.is_busy => keeper.keep(&notice, main),
            _ => keeper.end(main),
        });
    });
}

pub fn tell_downloaded(title: &str, text: &str) {
    let content = UNMutableNotificationContent::new();
    content.setTitle(&NSString::from_str(title));
    content.setBody(&NSString::from_str(text));
    let id = NSString::from_str(DONE);
    let request = UNNotificationRequest::requestWithIdentifier_content_trigger(&id, &content, None);
    let shown = RcBlock::new(|error: *mut NSError| {
        // SAFETY: the system passes an error that lives until the call is over, or nothing.
        if let Some(error) = unsafe { error.as_ref() } {
            log::info!("the notification of the downloads: {}", error.localizedDescription());
        }
    });
    UNUserNotificationCenter::currentNotificationCenter()
        .addNotificationRequest_withCompletionHandler(&request, Some(&shown));
}

pub fn forget_downloaded() {
    let ids = NSArray::from_retained_slice(&[NSString::from_str(DONE)]);
    UNUserNotificationCenter::currentNotificationCenter().removeDeliveredNotificationsWithIdentifiers(&ids);
}

// iOS asks once, and remembers the answer.
pub fn ask_for_notifications() {
    let answered = RcBlock::new(|is_allowed: Bool, _: *mut NSError| {
        if !is_allowed.as_bool() {
            log::info!("notifications aren't allowed");
        }
    });
    UNUserNotificationCenter::currentNotificationCenter()
        .requestAuthorizationWithOptions_completionHandler(UNAuthorizationOptions::Alert, &answered);
}
