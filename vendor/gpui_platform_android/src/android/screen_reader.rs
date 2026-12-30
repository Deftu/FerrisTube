use super::host::Host;
use accesskit::{ActionHandler, ActionRequest, ActivationHandler, TreeUpdate};
use accesskit_android::InjectingAdapter;
use gpui::A11yCallbacks;
use std::{
    cell::RefCell,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

/// What the window has in it, for screen readers. Nothing is worked out while none runs.
#[derive(Default)]
pub(crate) struct ScreenReader {
    callbacks: RefCell<Option<Callbacks>>,
    adapter: RefCell<Option<InjectingAdapter>>,
}

#[derive(Clone)]
struct Callbacks(Arc<Mutex<A11yCallbacks>>);

impl Callbacks {
    fn lock(&self) -> MutexGuard<'_, A11yCallbacks> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl ActivationHandler for Callbacks {
    fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
        (self.lock().activation)()
    }
}

impl ActionHandler for Callbacks {
    fn do_action(&mut self, request: ActionRequest) {
        (self.lock().action)(request);
    }
}

impl ScreenReader {
    pub(crate) fn set_callbacks(&self, callbacks: A11yCallbacks, host: Option<&Host>) {
        *self.callbacks.borrow_mut() = Some(Callbacks(Arc::new(Mutex::new(callbacks))));
        self.attach(host);
    }

    /// Each view needs an adapter of its own. A new one stays quiet until a screen reader asks.
    pub(crate) fn attach(&self, host: Option<&Host>) {
        self.adapter.take();
        let callbacks = self.callbacks.borrow().clone();
        if let (Some(host), Some(callbacks)) = (host, callbacks) {
            match host.screen_reader_adapter(callbacks.clone(), callbacks) {
                Ok(adapter) => *self.adapter.borrow_mut() = Some(adapter),
                Err(error) => log::error!("screen readers won't see this window: {error:#}"),
            }
        }
    }

    /// The last screen reader has ended.
    pub(crate) fn stop(&self, host: Option<&Host>) {
        let callbacks = self.callbacks.borrow().clone();
        if let Some(callbacks) = callbacks {
            (callbacks.lock().deactivation)();
            self.attach(host);
        }
    }

    pub(crate) fn update(&self, update: TreeUpdate) {
        if let Some(adapter) = &mut *self.adapter.borrow_mut() {
            adapter.update_if_active(|| update);
        }
    }
}
