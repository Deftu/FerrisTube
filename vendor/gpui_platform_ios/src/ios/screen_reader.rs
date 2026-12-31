// Written for FerrisTube. See PATCHES.md.
use accesskit::{ActionHandler, ActionRequest, ActivationHandler, DeactivationHandler, TreeUpdate};
use accesskit_ios::{Adapter, CGPoint as AdapterPoint, QueuedEvents};
use gpui::A11yCallbacks;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_core_foundation::CGPoint;
use objc2_ui_kit::UIView;
use std::cell::RefCell;
use std::ptr::null_mut;
use std::rc::Rc;

/// What the window has in it, for VoiceOver. Nothing is worked out while nobody asks.
#[derive(Default)]
pub(super) struct ScreenReader {
    adapter: RefCell<Option<Adapter>>,
    /// UIKit can ask back while it hears of these, so they wait until the frame is done.
    news: RefCell<Vec<QueuedEvents>>,
}

#[derive(Clone)]
struct Callbacks(Rc<A11yCallbacks>);

impl ActivationHandler for Callbacks {
    fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
        (self.0.activation)()
    }
}

impl ActionHandler for Callbacks {
    fn do_action(&mut self, request: ActionRequest) {
        (self.0.action)(request);
    }
}

impl DeactivationHandler for Callbacks {
    fn deactivate_accessibility(&mut self) {
        (self.0.deactivation)();
    }
}

impl ScreenReader {
    pub(super) fn start(&self, view: &Retained<UIView>, callbacks: A11yCallbacks) {
        let callbacks = Callbacks(Rc::new(callbacks));
        // SAFETY: the view is alive, and the adapter only keeps a weak reference to it.
        let adapter = unsafe {
            Adapter::new(
                Retained::as_ptr(view).cast_mut().cast(),
                callbacks.clone(),
                callbacks.clone(),
                callbacks,
            )
        };
        *self.adapter.borrow_mut() = Some(adapter);
    }

    pub(super) fn update(&self, update: TreeUpdate) {
        let news = self
            .adapter
            .borrow()
            .as_ref()
            .and_then(|adapter| adapter.update_if_active(|| update));
        self.news.borrow_mut().extend(news);
    }

    pub(super) fn appeared(&self) {
        let news = self
            .adapter
            .borrow()
            .as_ref()
            .and_then(Adapter::view_did_appear);
        self.news.borrow_mut().extend(news);
        self.tell();
    }

    pub(super) fn tell(&self) {
        if self.news.borrow().is_empty() {
            return;
        }
        for news in self.news.take() {
            news.raise();
        }
    }

    /// Never the view itself. Asking is what starts all of this.
    pub(super) fn is_element(&self) -> bool {
        self.adapter
            .borrow()
            .as_ref()
            .is_some_and(Adapter::is_accessibility_element)
    }

    pub(super) fn elements(&self) -> *mut AnyObject {
        self.adapter
            .borrow()
            .as_ref()
            .map_or(null_mut(), |adapter| {
                adapter.accessibility_elements().cast()
            })
    }

    pub(super) fn hit_test(&self, point: CGPoint) -> *mut AnyObject {
        let point = AdapterPoint {
            x: point.x,
            y: point.y,
        };
        self.adapter
            .borrow()
            .as_ref()
            .map_or(null_mut(), |adapter| adapter.hit_test(point).cast())
    }
}
