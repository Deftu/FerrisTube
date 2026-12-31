mod facts;
mod permission;
mod service;

use std::collections::HashMap;
use std::ffi::{CStr, CString, c_char, c_void};
use std::net::{IpAddr, SocketAddr};
use std::ptr::null;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Error, Result, anyhow};
use dispatch2::{DispatchQueue, DispatchRetained, DispatchTime};
use libc::{AF_INET, AF_INET6, sockaddr, sockaddr_in, sockaddr_in6};

pub use self::permission::refusals;
use self::service::{
    DNSServiceBrowse, DNSServiceGetAddrInfo, DNSServiceRef, DNSServiceRegister, DNSServiceResolve, Operation, start,
};
use crate::{Hear, Heard, Neighbour, Notice, random_name};

const ADD: u32 = 2;
const MORE_COMING: u32 = 1;
const NO_RENAMING: u32 = 8;
const EVERY_NETWORK: u32 = 0;
const BOTH_KINDS: u32 = 3;
// The person doesn't let the app look around in the network.
const NOT_ALLOWED: i32 = -65570;
// More than any home has.
const MOST: usize = 64;
// Longer than the system takes to say that the person has refused it.
const SETTLES: Duration = Duration::from_secs(1);
const TRIES_AGAIN: Duration = Duration::from_secs(3);

// Apple only lets an app send to all devices itself if it has asked for that right in writing. The system's own service
// does it for every app that names what it looks for in its `Info.plist`.
//
// Says the notice and listens until it's dropped.
pub struct Nearby {
    queue: DispatchRetained<DispatchQueue>,
    search: SendPointer,
}

// Only the queue reads what it points to.
#[derive(Clone, Copy)]
struct SendPointer(*mut Search);

// SAFETY: see above.
unsafe impl Send for SendPointer {}
// SAFETY: see above.
unsafe impl Sync for SendPointer {}

impl SendPointer {
    fn get(self) -> *mut Search {
        self.0
    }
}

struct Search {
    hear: Hear,
    queue: DispatchRetained<DispatchQueue>,
    service: CString,
    found: HashMap<String, Box<Found>>,
    // They have to end before what they point to does.
    browsing: Option<Operation>,
    notice: Option<Operation>,
    is_refused: bool,
    // Gone with the search, for what comes later on the queue.
    alive: Arc<()>,
}

struct Found {
    search: SendPointer,
    name: String,
    network: u32,
    port: u16,
    facts: HashMap<String, String>,
    addresses: Vec<SocketAddr>,
    resolving: Option<Operation>,
    looking_up: Option<Operation>,
}

// `service` is like "_name._udp".
pub fn join(service: &str, notice: Option<Notice>, hear: Hear) -> Result<Nearby> {
    let service = CString::new(service).context("the service has an odd name")?;
    let words = notice.map(|notice| Ok::<_, Error>((notice.port, facts::write(&notice.facts)?))).transpose()?;
    let queue = DispatchQueue::new("dev.deftu.ferristube.nearby", None);
    let search = Search {
        hear,
        queue: queue.clone(),
        service,
        found: HashMap::new(),
        browsing: None,
        notice: None,
        is_refused: false,
        alive: Arc::default(),
    };
    let search = SendPointer(Box::into_raw(Box::new(search)));
    queue.exec_async(move || {
        // SAFETY: this is the queue, which frees the search after this.
        unsafe {
            browse(search);
            if let Some((port, facts)) = words
                && let Err(error) = announce(search, port, &facts)
            {
                log::warn!("the devices nearby don't hear of this one: {error:#}");
            }
        }
    });
    Ok(Nearby { queue, search })
}

// SAFETY: only for the search's queue, as long as there is the search.
unsafe fn browse(pointer: SendPointer) {
    let context: *mut c_void = pointer.get().cast();
    // SAFETY: as the caller promises.
    let search = unsafe { &mut *pointer.get() };
    search.is_refused = false;
    search.browsing = None;
    // SAFETY: the text lives as long as the search, and the search until its operations have ended.
    let browsing = start(&search.queue, |operation| unsafe {
        DNSServiceBrowse(operation, 0, EVERY_NETWORK, search.service.as_ptr(), null(), on_browsed, context)
    });
    match browsing {
        Ok(browsing) => {
            search.browsing = Some(browsing);
            search.later(pointer, SETTLES, settle);
        }
        Err(error) => search.fail(pointer, error),
    }
}

// The system only speaks up about a no. SAFETY: as for `browse`.
unsafe fn settle(pointer: SendPointer) {
    // SAFETY: as the caller promises.
    if !unsafe { &*pointer.get() }.is_refused {
        permission::tell(false);
    }
}

// SAFETY: as for `browse`.
unsafe fn announce(pointer: SendPointer, port: u16, facts: &[u8]) -> Result<()> {
    let context: *mut c_void = pointer.get().cast();
    // SAFETY: as the caller promises.
    let search = unsafe { &mut *pointer.get() };
    let name = CString::new(random_name())?;
    let length = u16::try_from(facts.len()).context("the notice is too long")?;
    // SAFETY: the texts live until the call is over, and the search until its operations have ended.
    let notice = start(&search.queue, |operation| unsafe {
        DNSServiceRegister(
            operation,
            NO_RENAMING,
            EVERY_NETWORK,
            name.as_ptr(),
            search.service.as_ptr(),
            null(),
            null(),
            port.to_be(),
            length,
            facts.as_ptr().cast(),
            None,
            context,
        )
    });
    search.notice = Some(notice.map_err(|error| anyhow!("the system refused it ({error})"))?);
    Ok(())
}

impl Search {
    // The person can change their mind in the settings any time, and nobody tells the app.
    fn fail(&mut self, pointer: SendPointer, error: i32) {
        self.is_refused = error == NOT_ALLOWED;
        if self.is_refused {
            permission::tell(true);
        } else {
            log::warn!("no devices nearby are found ({error})");
        }
        self.later(pointer, TRIES_AGAIN, browse);
    }

    fn later(&self, pointer: SendPointer, pause: Duration, act: unsafe fn(SendPointer)) {
        let alive = Arc::downgrade(&self.alive);
        let Ok(when) = DispatchTime::try_from(pause) else { return };
        let _ = self.queue.after(when, move || {
            if alive.strong_count() > 0 {
                // SAFETY: this is the queue, and the search is still there.
                unsafe { act(pointer) };
            }
        });
    }
}

impl Drop for Nearby {
    fn drop(&mut self) {
        let search = self.search;
        // SAFETY: it came from a box, nothing on the queue uses it after this, and its operations end with it.
        self.queue.exec_async(move || drop(unsafe { Box::from_raw(search.get()) }));
    }
}

// SAFETY: the text has to end with a zero, and to live until the call is over.
unsafe fn text(text: *const c_char) -> String {
    // SAFETY: as the caller promises.
    unsafe { CStr::from_ptr(text) }.to_string_lossy().into_owned()
}

unsafe extern "C" fn on_browsed(
    _: DNSServiceRef,
    flags: u32,
    network: u32,
    error: i32,
    name: *const c_char,
    service: *const c_char,
    domain: *const c_char,
    context: *mut c_void,
) {
    // SAFETY: the context is the search, which only this queue uses, and which outlives its operations.
    let search = unsafe { &mut *context.cast::<Search>() };
    if error != 0 {
        return search.fail(SendPointer(context.cast()), error);
    }
    permission::tell(false);
    // SAFETY: after a success, they are texts that live until the call is over.
    let (called, kind, place) = unsafe { (text(name), text(service), text(domain)) };
    let key = format!("{called}.{kind}{place}%{network}");
    if flags & ADD == 0 {
        if search.found.remove(&key).is_some() {
            (search.hear)(Heard::Gone(key));
        }
        return;
    }
    if search.found.len() >= MOST {
        return;
    }
    let mut found = Box::new(Found {
        search: SendPointer(search),
        name: key.clone(),
        network,
        port: 0,
        facts: HashMap::new(),
        addresses: Vec::new(),
        resolving: None,
        looking_up: None,
    });
    let context: *mut c_void = (&raw mut *found).cast();
    // SAFETY: the texts live until the call is over, and what was found until its operations have ended.
    let resolving = start(&search.queue, |operation| unsafe {
        DNSServiceResolve(operation, 0, network, name, service, domain, on_resolved, context)
    });
    match resolving {
        Ok(resolving) => {
            found.resolving = Some(resolving);
            search.found.insert(key, found);
        }
        Err(error) => log::warn!("a device nearby doesn't say where it is ({error})"),
    }
}

unsafe extern "C" fn on_resolved(
    _: DNSServiceRef,
    _: u32,
    _: u32,
    error: i32,
    _: *const c_char,
    host: *const c_char,
    port: u16,
    length: u16,
    facts: *const u8,
    context: *mut c_void,
) {
    if error != 0 {
        return;
    }
    // SAFETY: the context is what was found, which only this queue uses, and which outlives its operations.
    let found = unsafe { &mut *context.cast::<Found>() };
    found.port = u16::from_be(port);
    if !facts.is_null() {
        // SAFETY: the system passes that many bytes, which live until the call is over.
        found.facts = facts::read(unsafe { std::slice::from_raw_parts(facts, length.into()) });
    }
    found.addresses.clear();
    // SAFETY: the search outlives what it has found.
    let queue = unsafe { &(*found.search.get()).queue };
    // SAFETY: the text lives until the call is over, and what was found until its operations have ended.
    let looking_up = start(queue, |operation| unsafe {
        DNSServiceGetAddrInfo(operation, 0, found.network, BOTH_KINDS, host, on_address, context)
    });
    match looking_up {
        Ok(looking_up) => found.looking_up = Some(looking_up),
        Err(error) => log::warn!("a device nearby has no address ({error})"),
    }
}

unsafe extern "C" fn on_address(
    _: DNSServiceRef,
    flags: u32,
    _: u32,
    error: i32,
    _: *const c_char,
    address: *const sockaddr,
    _: u32,
    context: *mut c_void,
) {
    if error != 0 {
        return;
    }
    // SAFETY: the context is what was found, which only this queue uses, and which outlives its operations.
    let found = unsafe { &mut *context.cast::<Found>() };
    // SAFETY: after a success, it's an address that lives until the call is over.
    if let Some(ip) = unsafe { ip(address) } {
        let address = SocketAddr::new(ip, found.port);
        found.addresses.retain(|known| *known != address);
        if flags & ADD != 0 {
            found.addresses.push(address);
        }
    }
    if flags & MORE_COMING == 0 && !found.addresses.is_empty() {
        let neighbour =
            Neighbour { name: found.name.clone(), addresses: found.addresses.clone(), facts: found.facts.clone() };
        // SAFETY: the search outlives what it has found.
        unsafe { ((*found.search.get()).hear)(Heard::Notice(neighbour)) };
    }
}

// SAFETY: it has to be null or a valid address of the kind that it names.
unsafe fn ip(address: *const sockaddr) -> Option<IpAddr> {
    // SAFETY: as the caller promises.
    let kind = i32::from(unsafe { address.as_ref() }?.sa_family);
    match kind {
        AF_INET => {
            // SAFETY: that's what this kind looks like.
            let address = unsafe { address.cast::<sockaddr_in>().read_unaligned() };
            Some(IpAddr::V4(u32::from_be(address.sin_addr.s_addr).into()))
        }
        AF_INET6 => {
            // SAFETY: that's what this kind looks like.
            let address = unsafe { address.cast::<sockaddr_in6>().read_unaligned() };
            // One that a device gave itself only works together with the name of the network card.
            Some(IpAddr::V6(address.sin6_addr.s6_addr.into()))
                .filter(|ip| matches!(ip, IpAddr::V6(ip) if !ip.is_unicast_link_local()))
        }
        _ => None,
    }
}
