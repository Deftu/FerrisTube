#[cfg(target_arch = "x86_64")]
mod stack;

use std::ffi::c_void;
use std::fmt::Write;
use std::fs::File;
use std::os::windows::io::{FromRawHandle, IntoRawHandle};
use std::ptr::null_mut;
use std::str::from_utf8;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicPtr, Ordering};

use windows::Win32::Foundation::{
    DUPLICATE_SAME_ACCESS, DuplicateHandle, EXCEPTION_ACCESS_VIOLATION, EXCEPTION_ILLEGAL_INSTRUCTION,
    EXCEPTION_IN_PAGE_ERROR, EXCEPTION_INT_DIVIDE_BY_ZERO, EXCEPTION_STACK_OVERFLOW, HANDLE, NTSTATUS,
};
use windows::Win32::Storage::FileSystem::WriteFile;
use windows::Win32::System::Diagnostics::Debug::{
    CONTEXT, CONTEXT_FULL_AMD64, EXCEPTION_POINTERS, GetThreadContext, LPTOP_LEVEL_EXCEPTION_FILTER, RtlCaptureContext,
    SetUnhandledExceptionFilter,
};
use windows::Win32::System::Memory::{MEMORY_BASIC_INFORMATION, VirtualQuery};
use windows::Win32::System::ProcessStatus::K32GetMappedFileNameW;
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentThread, GetCurrentThreadId, ResumeThread, SuspendThread,
};

#[cfg(target_arch = "x86_64")]
use self::stack::{STACK, frames, read};
use crate::CRASHED;
use crate::line::{Line, seconds};

const CONTINUE_SEARCH: i32 = 0;
// What Microsoft's compiler throws for C++.
const CPP_EXCEPTION: NTSTATUS = NTSTATUS(0xE06D_7363_u32 as i32);
const FRAMES: usize = 48;

static FILE: AtomicPtr<c_void> = AtomicPtr::new(null_mut());
static IS_DOWN: AtomicBool = AtomicBool::new(false);
static BEFORE: OnceLock<LPTOP_LEVEL_EXCEPTION_FILTER> = OnceLock::new();

pub fn keep(file: File) {
    drop_file(FILE.swap(file.into_raw_handle(), Ordering::AcqRel));
}

pub fn close() {
    drop_file(FILE.swap(null_mut(), Ordering::AcqRel));
}

fn drop_file(handle: *mut c_void) {
    if !handle.is_null() {
        // SAFETY: it came from `into_raw_handle`, and nobody else can take it out of `FILE` again.
        drop(unsafe { File::from_raw_handle(handle) });
    }
}

pub fn write(bytes: &[u8]) -> bool {
    let file = FILE.load(Ordering::Acquire);
    // SAFETY: the handle is open as long as it's in `FILE`. If it was closed just now, Windows refuses it.
    !file.is_null() && unsafe { WriteFile(HANDLE(file), Some(bytes), None, None) }.is_ok()
}

pub fn watch() {
    BEFORE.get_or_init(|| {
        // SAFETY: both functions have the signature that is asked for and stay there until the process ends.
        unsafe {
            // `abort` in C and C++ ends the process without the filter.
            libc::signal(libc::SIGABRT, aborted as *const () as usize);
            SetUnhandledExceptionFilter(Some(filter))
        }
    });
}

// Runs on the thread that has crashed, with what is left of its stack. Nothing in here takes memory or a lock of Windows'
// loader, because the crash can have happened while somebody held them.
unsafe extern "system" fn filter(info: *const EXCEPTION_POINTERS) -> i32 {
    if !IS_DOWN.swap(true, Ordering::AcqRel) {
        // SAFETY: Windows passes the record and the registers of the crash.
        let (record, context) = unsafe { ((*info).ExceptionRecord.as_ref(), (*info).ContextRecord.as_ref()) };
        if let Some(record) = record {
            let details = (record.NumberParameters >= 2).then_some(&record.ExceptionInformation);
            tell(record.ExceptionCode, record.ExceptionAddress as usize, details);
            if let Some(context) = context.filter(|_| record.ExceptionCode != EXCEPTION_STACK_OVERFLOW) {
                tell_frames(context);
            }
        }
    }
    match BEFORE.get() {
        // SAFETY: with what Windows passed to this one.
        Some(Some(before)) => unsafe { before(info) },
        _ => CONTINUE_SEARCH,
    }
}

extern "C" fn aborted(_: i32) {
    if IS_DOWN.swap(true, Ordering::AcqRel) {
        return;
    }
    let mut line = Line::new();
    let _ = write!(line, "{CRASHED}native code gave up (abort), ");
    end(line);
    let mut registers = Registers(CONTEXT::default());
    // SAFETY: it writes the registers of this thread into it.
    unsafe { RtlCaptureContext(&mut registers.0) };
    tell_frames(&registers.0);
}

fn tell(code: NTSTATUS, address: usize, details: Option<&[usize; 15]>) {
    let name = match code {
        EXCEPTION_ACCESS_VIOLATION => "access violation",
        EXCEPTION_STACK_OVERFLOW => "stack overflow",
        EXCEPTION_ILLEGAL_INSTRUCTION => "illegal instruction",
        EXCEPTION_IN_PAGE_ERROR => "a file couldn't be read",
        EXCEPTION_INT_DIVIDE_BY_ZERO => "division by zero",
        CPP_EXCEPTION => "C++ exception",
        _ => "exception",
    };
    let mut line = Line::new();
    let _ = write!(line, "{CRASHED}{name} ({:#010x})", code.0);
    if let Some([kind, at, ..]) = details.filter(|_| code == EXCEPTION_ACCESS_VIOLATION) {
        let what = match kind {
            0 => "reading",
            1 => "writing",
            _ => "running",
        };
        let _ = write!(line, " {what} {at:#x}");
    }
    let _ = line.write_str(" in ");
    place(&mut line, address);
    let _ = line.write_str(", ");
    end(line);
}

fn end(mut line: Line) {
    // SAFETY: it has no conditions.
    let _ = writeln!(line, "thread {}, {}", unsafe { GetCurrentThreadId() }, seconds());
    write(line.bytes());
}

// Windows wants its registers at an address that divides by 16.
#[repr(C, align(16))]
struct Registers(CONTEXT);

fn tell_frames(context: &CONTEXT) {
    let mut number = 0;
    walk(context, |address| {
        let mut line = Line::new();
        let _ = write!(line, "    {number}: ");
        place(&mut line, address);
        let _ = line.write_str("\n");
        write(line.bytes());
        number += 1;
    });
}

// Without memory and without the loader's lock.
#[cfg(target_arch = "x86_64")]
fn walk(context: &CONTEXT, mut tell: impl FnMut(usize)) {
    use windows::Win32::System::Diagnostics::Debug::{RtlLookupFunctionEntry, RtlVirtualUnwind, UNW_FLAG_NHANDLER};

    let mut registers = Registers(*context);
    let context = &mut registers.0;
    for number in 0..FRAMES {
        let address = context.Rip;
        if address == 0 {
            return;
        }
        tell(address as usize);
        let mut base = 0;
        // SAFETY: it only looks the address up.
        let entry = unsafe { RtlLookupFunctionEntry(address, &mut base, None) };
        if entry.is_null() {
            // Only the first one can be a function without an entry, which has nothing but its way back on the stack.
            let stack = context.Rsp as usize;
            if number > 0 || !is_readable(stack) {
                return;
            }
            // SAFETY: it was checked right before, and the stack is aligned to at least 8 bytes at a call.
            context.Rip = unsafe { (stack as *const u64).read_unaligned() };
            context.Rsp += 8;
            continue;
        }
        let (mut data, mut frame) = (null_mut(), 0);
        // SAFETY: the entry belongs to this address, and everything else is written by the call.
        unsafe {
            RtlVirtualUnwind(UNW_FLAG_NHANDLER, base, address, entry, context, &mut data, &mut frame, None);
        }
    }
}

#[cfg(not(target_arch = "x86_64"))]
fn walk(_: &CONTEXT, _: impl FnMut(usize)) {}

static MAIN_THREAD: AtomicPtr<c_void> = AtomicPtr::new(null_mut());

pub fn remember_main_thread() {
    let mut thread = HANDLE::default();
    // SAFETY: both stand for this process and this thread, and the new handle is never closed.
    let copied = unsafe {
        let process = GetCurrentProcess();
        DuplicateHandle(process, GetCurrentThread(), process, &mut thread, 0, false, DUPLICATE_SAME_ACCESS)
    };
    if copied.is_ok() {
        MAIN_THREAD.store(thread.0, Ordering::Release);
    }
}

// The thread may hold any lock while it stands still, so it only does for two copies, and everything else comes later.
#[cfg(target_arch = "x86_64")]
pub fn main_thread_frames() -> Vec<usize> {
    let thread = HANDLE(MAIN_THREAD.load(Ordering::Acquire));
    let mut registers = Registers(CONTEXT { ContextFlags: CONTEXT_FULL_AMD64, ..Default::default() });
    let mut stack = vec![0; STACK];
    // SAFETY: zeros are registers too. The handle is the one of the main thread, or null, which Windows refuses. It always
    // goes on again.
    let copied = unsafe {
        if thread.is_invalid() || SuspendThread(thread) == u32::MAX {
            return Vec::new();
        }
        let copied =
            GetThreadContext(thread, &mut registers.0).is_ok().then(|| read(registers.0.Rsp as usize, &mut stack));
        ResumeThread(thread);
        copied
    };
    stack.truncate(copied.unwrap_or_default());
    frames(&registers.0, &stack)
}

#[cfg(not(target_arch = "x86_64"))]
pub fn main_thread_frames() -> Vec<usize> {
    Vec::new()
}

fn about(address: usize) -> Option<MEMORY_BASIC_INFORMATION> {
    let mut about = MEMORY_BASIC_INFORMATION::default();
    // SAFETY: it only writes into `about`, whose size it gets.
    let written = unsafe { VirtualQuery(Some(address as *const c_void), &mut about, size_of_val(&about)) };
    (written > 0).then_some(about)
}

#[cfg(target_arch = "x86_64")]
fn is_readable(address: usize) -> bool {
    use windows::Win32::System::Memory::{MEM_COMMIT, PAGE_GUARD, PAGE_NOACCESS};
    about(address).is_some_and(|about| {
        about.State == MEM_COMMIT && about.Protect & (PAGE_GUARD | PAGE_NOACCESS) == Default::default()
    })
}

// A name from the system instead of the loader, whose lock may be taken.
fn module(address: usize, name: &mut Line) -> Option<usize> {
    let base = about(address)?.AllocationBase;
    let mut path = [0; 320];
    // SAFETY: it writes as much as fits, and the process is this one.
    let len = unsafe { K32GetMappedFileNameW(GetCurrentProcess(), base, &mut path) } as usize;
    let path = path.get(..len).filter(|path| !path.is_empty())?;
    let file = path.rsplit(|letter| *letter == u16::from(b'\\')).next()?;
    for letter in char::decode_utf16(file.iter().copied()) {
        let _ = name.write_char(letter.unwrap_or('?'));
    }
    address.checked_sub(base as usize)
}

fn place(line: &mut Line, address: usize) {
    let mut name = Line::new();
    let _ = match module(address, &mut name) {
        Some(offset) => write!(line, "{}+{offset:#x}", from_utf8(name.bytes()).unwrap_or("?")),
        None => write!(line, "{address:#x}"),
    };
}

pub fn place_of(address: usize) -> Option<(String, usize)> {
    let mut name = Line::new();
    let offset = module(address, &mut name)?;
    Some((String::from_utf8_lossy(name.bytes()).into_owned(), offset))
}
