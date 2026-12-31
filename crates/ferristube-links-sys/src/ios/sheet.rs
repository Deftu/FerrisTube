use anyhow::Result;
use ferristube_ios_sys::{on_main, present, top_controller};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::{NSArray, NSString, NSURL};
use objc2_link_presentation::LPLinkMetadata;
use objc2_ui_kit::{UIActivityItemSource, UIActivityType, UIActivityViewController, UIPopoverArrowDirection};

struct Shared {
    // An address if it is one, or else text.
    item: Retained<AnyObject>,
    address: Option<Retained<NSURL>>,
    title: Retained<NSString>,
}

define_class!(
    // SAFETY: `NSObject` has no rules for its subclasses, and this one has no `Drop`.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Shared]
    struct Item;

    // SAFETY: it has no conditions.
    unsafe impl NSObjectProtocol for Item {}

    // SAFETY: the methods have the types of the protocol.
    unsafe impl UIActivityItemSource for Item {
        #[unsafe(method_id(activityViewControllerPlaceholderItem:))]
        fn placeholder(&self, _: &UIActivityViewController) -> Retained<AnyObject> {
            self.ivars().item.clone()
        }

        #[unsafe(method_id(activityViewController:itemForActivityType:))]
        fn item(&self, _: &UIActivityViewController, _: Option<&UIActivityType>) -> Option<Retained<AnyObject>> {
            Some(self.ivars().item.clone())
        }

        #[unsafe(method_id(activityViewController:subjectForActivityType:))]
        fn subject(&self, _: &UIActivityViewController, _: Option<&UIActivityType>) -> Retained<NSString> {
            self.ivars().title.clone()
        }

        // Without this, iOS loads the page for its name and picture, before the person has chosen anything.
        #[unsafe(method_id(activityViewControllerLinkMetadata:))]
        fn about(&self, _: &UIActivityViewController) -> Option<Retained<LPLinkMetadata>> {
            let Shared { address, title, .. } = self.ivars();
            // SAFETY: none of them has any conditions.
            unsafe {
                let about = LPLinkMetadata::new();
                about.setOriginalURL(address.as_deref());
                about.setURL(address.as_deref());
                about.setTitle(Some(title));
                Some(about)
            }
        }
    }
);

impl Item {
    fn new(shared: Shared, main: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(main).set_ivars(shared);
        // SAFETY: `init` is the initializer of `NSObject`.
        unsafe { msg_send![super(this), init] }
    }
}

pub fn share(title: Option<&str>, text: &str) -> Result<()> {
    let (title, text) = (title.unwrap_or(text).to_owned(), text.to_owned());
    on_main(move |main| open(&title, &text, main));
    Ok(())
}

fn open(title: &str, text: &str, main: MainThreadMarker) {
    let words = NSString::from_str(text);
    let address = if text.starts_with("https://") { NSURL::URLWithString(&words) } else { None };
    let item: Retained<AnyObject> = match &address {
        Some(address) => address.clone().into(),
        None => words.into(),
    };
    let item = Item::new(Shared { item, address, title: NSString::from_str(title) }, main);
    let item: &AnyObject = &item;
    let items = NSArray::from_retained_slice(&[item.retain()]);
    // SAFETY: the item follows the protocol that this needs.
    let sheet = unsafe {
        UIActivityViewController::initWithActivityItems_applicationActivities(
            UIActivityViewController::alloc(main),
            &items,
            None,
        )
    };
    // An iPad shows it as a bubble, and ends the app if that has no place.
    let view = top_controller(main).and_then(|top| top.view());
    if let (Some(bubble), Some(view)) = (sheet.popoverPresentationController(), view) {
        let room = view.bounds().size;
        bubble.setSourceView(Some(&view));
        bubble.setSourceRect(CGRect::new(CGPoint::new(room.width / 2.0, room.height / 2.0), CGSize::ZERO));
        bubble.setPermittedArrowDirections(UIPopoverArrowDirection::empty());
    }
    present(&sheet, main);
}
