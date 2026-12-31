use std::mem::forget;

use block2::DynBlock;
use ferristube_ios_sys::{Topic, happened};
use objc2::rc::Retained;
use objc2::runtime::{NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{AnyThread, define_class, msg_send};
use objc2_user_notifications::{
    UNNotificationDefaultActionIdentifier, UNNotificationResponse, UNUserNotificationCenter,
    UNUserNotificationCenterDelegate,
};

use super::DONE;

define_class!(
    // SAFETY: `NSObject` has no rules for its subclasses, and this one has no `Drop`.
    #[unsafe(super(NSObject))]
    struct Listener;

    // SAFETY: it has no conditions.
    unsafe impl NSObjectProtocol for Listener {}

    // SAFETY: the method has the types of the protocol.
    unsafe impl UNUserNotificationCenterDelegate for Listener {
        #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
        fn on_response(
            &self,
            _: &UNUserNotificationCenter,
            response: &UNNotificationResponse,
            done: &DynBlock<dyn Fn()>,
        ) {
            // SAFETY: it's a constant of the framework.
            if &*response.actionIdentifier() == unsafe { UNNotificationDefaultActionIdentifier } {
                let id = response.notification().request().identifier().to_string();
                happened(if id == DONE { Topic::Downloads } else { Topic::Notification }, id);
            }
            done.call(());
        }
    }
);

// Goes before the app's start, or the press that started the app is lost.
pub fn hear_presses() {
    // SAFETY: `init` is the initializer of `NSObject`.
    let listener: Retained<Listener> = unsafe { msg_send![super(Listener::alloc().set_ivars(())), init] };
    UNUserNotificationCenter::currentNotificationCenter().setDelegate(Some(ProtocolObject::from_ref(&*listener)));
    // The system only holds it weakly, and it's needed for as long as the app runs.
    forget(listener);
}
