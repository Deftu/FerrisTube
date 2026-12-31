// Adapted from GPUI (Apache-2.0, Zed Industries). See THIRD-PARTY.md.

use block2::DynBlock;
use futures::channel::mpsc::UnboundedSender;
use objc2::rc::Retained;
use objc2::runtime::{NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{AnyThread, DefinedClass, define_class, msg_send};
use objc2_user_notifications::{
    UNNotification, UNNotificationDefaultActionIdentifier, UNNotificationPresentationOptions, UNNotificationResponse,
    UNUserNotificationCenter, UNUserNotificationCenterDelegate,
};

struct Clicks(UnboundedSender<String>);

define_class!(
    // SAFETY: `NSObject` has no rules for its subclasses, and this one has no `Drop`.
    #[unsafe(super(NSObject))]
    #[ivars = Clicks]
    struct Delegate;

    // SAFETY: it has no conditions.
    unsafe impl NSObjectProtocol for Delegate {}

    // SAFETY: the methods have the types of the protocol.
    unsafe impl UNUserNotificationCenterDelegate for Delegate {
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
                let _ = self.ivars().0.unbounded_send(id);
            }
            done.call(());
        }

        // Without this, none shows while the app is in front.
        #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
        fn on_present(
            &self,
            _: &UNUserNotificationCenter,
            _: &UNNotification,
            done: &DynBlock<dyn Fn(UNNotificationPresentationOptions)>,
        ) {
            done.call((UNNotificationPresentationOptions::Banner
                | UNNotificationPresentationOptions::List
                | UNNotificationPresentationOptions::Sound,));
        }
    }
);

impl Delegate {
    fn new(clicks: UnboundedSender<String>) -> Retained<Self> {
        let this = Self::alloc().set_ivars(Clicks(clicks));
        // SAFETY: `init` is the initializer of `NSObject`.
        unsafe { msg_send![super(this), init] }
    }
}

// The system only holds the delegate weakly.
pub struct Listener(#[expect(dead_code, reason = "it only has to be kept")] Retained<Delegate>);

impl Listener {
    pub fn new(clicks: UnboundedSender<String>, center: &UNUserNotificationCenter) -> Self {
        let delegate = Delegate::new(clicks);
        center.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
        Self(delegate)
    }
}
