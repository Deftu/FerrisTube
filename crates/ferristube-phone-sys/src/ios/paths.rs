use std::ffi::c_int;
use std::mem::forget;
use std::ptr::NonNull;
use std::sync::Once;

use block2::{DynBlock, RcBlock};
use dispatch2::DispatchQueue;
use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use objc2::Message;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use parking_lot::Mutex;

use crate::Network;

const SATISFIED: c_int = 1;
// There would be one if something asked for it, as with some VPNs.
const SATISFIABLE: c_int = 3;
const WIFI: c_int = 1;
const CELLULAR: c_int = 2;
const WIRED: c_int = 3;

// There is no crate for this framework. Its objects are Objective-C's.
#[link(name = "Network", kind = "framework")]
unsafe extern "C" {
    fn nw_path_monitor_create() -> *mut AnyObject;
    fn nw_path_monitor_set_queue(monitor: &AnyObject, queue: &DispatchQueue);
    fn nw_path_monitor_set_update_handler(monitor: &AnyObject, handler: &DynBlock<dyn Fn(NonNull<AnyObject>)>);
    fn nw_path_monitor_start(monitor: &AnyObject);
    fn nw_path_get_status(path: &AnyObject) -> c_int;
    fn nw_path_is_expensive(path: &AnyObject) -> bool;
    fn nw_path_uses_interface_type(path: &AnyObject, kind: c_int) -> bool;
    fn nw_path_is_equal(path: &AnyObject, other: &AnyObject) -> bool;
}

struct Path(Retained<AnyObject>);

// SAFETY: a path never changes, and the framework allows its objects on every thread.
unsafe impl Send for Path {}

impl Path {
    fn uses(&self, kind: c_int) -> bool {
        // SAFETY: it's a path of the framework.
        unsafe { nw_path_uses_interface_type(&self.0, kind) }
    }

    fn network(&self) -> Network {
        // SAFETY: as above.
        let (status, is_expensive) = unsafe { (nw_path_get_status(&self.0), nw_path_is_expensive(&self.0)) };
        match status {
            SATISFIED | SATISFIABLE if is_expensive || self.uses(CELLULAR) => Network::CostsMoney,
            SATISFIED | SATISFIABLE => Network::Free,
            _ => Network::None,
        }
    }

    fn is_local(&self) -> bool {
        self.network() != Network::None && (self.uses(WIFI) || self.uses(WIRED))
    }

    fn is_same(&self, other: &Self) -> bool {
        // SAFETY: both are paths of the framework.
        unsafe { nw_path_is_equal(&self.0, &other.0) }
    }
}

struct Watch {
    // Nothing until iOS has said, which it does right after the start.
    path: Option<Path>,
    networks: Option<UnboundedSender<Network>>,
    local: Option<UnboundedSender<bool>>,
}

static WATCH: Mutex<Watch> = Mutex::new(Watch { path: None, networks: None, local: None });

impl Watch {
    fn change(&mut self, path: Path) {
        let before = self.path.as_ref();
        let (network, is_local) = (path.network(), path.is_local());
        if before.map(Path::network) != Some(network)
            && let Some(networks) = &self.networks
        {
            let _ = networks.unbounded_send(network);
        }
        // Another Wi-Fi is news too, as other devices are there.
        let is_news = before.is_none_or(|before| before.is_local() != is_local || (is_local && !before.is_same(&path)));
        if let Some(local) = self.local.as_ref().filter(|_| is_news) {
            let _ = local.unbounded_send(is_local);
        }
        self.path = Some(path);
    }
}

fn watch() {
    static STARTED: Once = Once::new();
    STARTED.call_once(|| {
        // SAFETY: it has no conditions, and gives away the only reference to a new object.
        let Some(monitor) = (unsafe { Retained::from_raw(nw_path_monitor_create()) }) else {
            log::warn!("the phone doesn't say what it's connected to");
            return;
        };
        let changed = RcBlock::new(|path: NonNull<AnyObject>| {
            // SAFETY: the system passes a path that lives until the call is over.
            WATCH.lock().change(Path(unsafe { path.as_ref() }.retain()));
        });
        let queue = DispatchQueue::new("dev.deftu.ferristube.network", None);
        // SAFETY: the monitor is new, and the block has the type that the system documents and can run on any thread.
        unsafe {
            nw_path_monitor_set_queue(&monitor, &queue);
            nw_path_monitor_set_update_handler(&monitor, &changed);
            nw_path_monitor_start(&monitor);
        }
        // It ends with the app.
        forget(monitor);
    });
}

pub fn networks() -> UnboundedReceiver<Network> {
    watch();
    let (tell, networks) = unbounded();
    let mut watch = WATCH.lock();
    if let Some(path) = &watch.path {
        let _ = tell.unbounded_send(path.network());
    }
    watch.networks = Some(tell);
    networks
}

pub fn local_networks() -> UnboundedReceiver<bool> {
    watch();
    let (tell, networks) = unbounded();
    let mut watch = WATCH.lock();
    if let Some(path) = &watch.path {
        let _ = tell.unbounded_send(path.is_local());
    }
    watch.local = Some(tell);
    networks
}

// Also true for somebody else's mobile data through Wi-Fi. False until iOS has said.
pub fn is_on_mobile_data() -> bool {
    watch();
    WATCH.lock().path.as_ref().is_some_and(|path| path.network() == Network::CostsMoney)
}
