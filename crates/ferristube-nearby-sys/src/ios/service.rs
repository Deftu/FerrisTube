use std::ffi::{c_char, c_void};
use std::ptr::null_mut;

use dispatch2::DispatchQueue;
use libc::sockaddr;

#[repr(C)]
pub struct Opaque([u8; 0]);

pub type DNSServiceRef = *mut Opaque;

type Browsed =
    unsafe extern "C" fn(DNSServiceRef, u32, u32, i32, *const c_char, *const c_char, *const c_char, *mut c_void);
type Resolved =
    unsafe extern "C" fn(DNSServiceRef, u32, u32, i32, *const c_char, *const c_char, u16, u16, *const u8, *mut c_void);
type Addressed = unsafe extern "C" fn(DNSServiceRef, u32, u32, i32, *const c_char, *const sockaddr, u32, *mut c_void);
type Registered =
    unsafe extern "C" fn(DNSServiceRef, u32, i32, *const c_char, *const c_char, *const c_char, *mut c_void);

// From `dns_sd.h`, which is a part of the system's own library.
unsafe extern "C" {
    pub fn DNSServiceBrowse(
        operation: *mut DNSServiceRef,
        flags: u32,
        network: u32,
        service: *const c_char,
        domain: *const c_char,
        reply: Browsed,
        context: *mut c_void,
    ) -> i32;
    pub fn DNSServiceResolve(
        operation: *mut DNSServiceRef,
        flags: u32,
        network: u32,
        name: *const c_char,
        service: *const c_char,
        domain: *const c_char,
        reply: Resolved,
        context: *mut c_void,
    ) -> i32;
    pub fn DNSServiceGetAddrInfo(
        operation: *mut DNSServiceRef,
        flags: u32,
        network: u32,
        kinds: u32,
        host: *const c_char,
        reply: Addressed,
        context: *mut c_void,
    ) -> i32;
    pub fn DNSServiceRegister(
        operation: *mut DNSServiceRef,
        flags: u32,
        network: u32,
        name: *const c_char,
        service: *const c_char,
        domain: *const c_char,
        host: *const c_char,
        port: u16,
        length: u16,
        facts: *const c_void,
        reply: Option<Registered>,
        context: *mut c_void,
    ) -> i32;
    fn DNSServiceSetDispatchQueue(operation: DNSServiceRef, queue: &DispatchQueue) -> i32;
    fn DNSServiceRefDeallocate(operation: DNSServiceRef);
}

// Goes on until it's dropped, which has to be on the queue where its answers come.
pub struct Operation(DNSServiceRef);

// SAFETY: the system allows it on every thread, as long as there's one at a time.
unsafe impl Send for Operation {}

impl Drop for Operation {
    fn drop(&mut self) {
        // SAFETY: nobody else ends it, and no answer comes any more.
        unsafe { DNSServiceRefDeallocate(self.0) };
    }
}

// Fails with the system's own number.
pub fn start(queue: &DispatchQueue, begin: impl FnOnce(*mut DNSServiceRef) -> i32) -> Result<Operation, i32> {
    let mut operation = null_mut();
    let error = begin(&mut operation);
    if error != 0 {
        return Err(error);
    }
    let operation = Operation(operation);
    // SAFETY: the operation is new.
    let error = unsafe { DNSServiceSetDispatchQueue(operation.0, queue) };
    if error == 0 { Ok(operation) } else { Err(error) }
}
