use std::ffi::{CStr, c_void};
use std::fs::File;
use std::mem::MaybeUninit;
use std::os::fd::{FromRawFd, IntoRawFd};
use std::sync::atomic::{AtomicI32, Ordering};

#[cfg(not(target_os = "android"))]
pub use self::signals::watch;

const NONE: i32 = -1;

static FILE: AtomicI32 = AtomicI32::new(NONE);

pub fn keep(file: File) {
    drop_file(FILE.swap(file.into_raw_fd(), Ordering::AcqRel));
}

pub fn close() {
    drop_file(FILE.swap(NONE, Ordering::AcqRel));
}

fn drop_file(number: i32) {
    if number != NONE {
        // SAFETY: it came from `into_raw_fd`, and nobody else can take it out of `FILE` again.
        drop(unsafe { File::from_raw_fd(number) });
    }
}

pub fn write(bytes: &[u8]) -> bool {
    let file = FILE.load(Ordering::Acquire);
    // SAFETY: the bytes are there for the whole call. Without a file, the number is one that the system refuses.
    unsafe { libc::write(file, bytes.as_ptr().cast(), bytes.len()) == bytes.len() as isize }
}

// Android's own handlers have to see a crash first, and they keep a report of it.
#[cfg(target_os = "android")]
pub fn watch() {}

// Takes locks, so it isn't for a signal handler.
pub fn place_of(address: usize) -> Option<(String, usize)> {
    let mut about = MaybeUninit::<libc::Dl_info>::zeroed();
    // SAFETY: it writes into `about`, whose fields can all be zero.
    let about = unsafe {
        if libc::dladdr(address as *const c_void, about.as_mut_ptr()) == 0 {
            return None;
        }
        about.assume_init()
    };
    if about.dli_fname.is_null() {
        return None;
    }
    // SAFETY: a name from the loader, which ends with a zero.
    let path = unsafe { CStr::from_ptr(about.dli_fname) }.to_string_lossy();
    let name = path.rsplit('/').next().unwrap_or(&path).to_owned();
    Some((name, address.checked_sub(about.dli_fbase as usize)?))
}

#[cfg(not(target_os = "android"))]
mod signals {
    use std::ffi::{c_int, c_void};
    use std::fmt::Write;
    use std::io::Error;
    use std::mem::zeroed;
    use std::ptr::{null, null_mut};
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicBool, Ordering};

    use libc::{SA_ONSTACK, SA_SIGINFO, SIGABRT, SIGBUS, SIGFPE, SIGILL, SIGSEGV, SIGTRAP, sigaction, siginfo_t};

    use super::super::modules;
    use super::write;
    use crate::CRASHED;
    use crate::line::{Line, seconds};

    const SIGNALS: [c_int; 6] = [SIGSEGV, SIGBUS, SIGILL, SIGFPE, SIGABRT, SIGTRAP];

    #[cfg(target_vendor = "apple")]
    const SI_USER: c_int = 0x10001;

    static BEFORE: OnceLock<[sigaction; 6]> = OnceLock::new();
    static IS_DOWN: AtomicBool = AtomicBool::new(false);

    // Has to run before an engine for WebAssembly starts: that one uses the same signals for errors in an extension, and
    // passes on only what isn't its own.
    pub fn watch() {
        BEFORE.get_or_init(|| {
            modules::follow();
            // SAFETY: a `sigaction` of zeros is valid, and each call only reads or writes the one that it gets.
            let before = SIGNALS.map(|signal| unsafe {
                let mut before: sigaction = zeroed();
                sigaction(signal, null(), &mut before);
                before
            });
            // SAFETY: the handler has the signature that `SA_SIGINFO` asks for. Until `BEFORE` is there, it does without.
            unsafe {
                let mut ours: sigaction = zeroed();
                ours.sa_sigaction = handle as *const () as usize;
                // On the spare stack, as the usual one can be full.
                ours.sa_flags = SA_SIGINFO | SA_ONSTACK;
                libc::sigemptyset(&mut ours.sa_mask);
                for signal in SIGNALS {
                    sigaction(signal, &ours, null_mut());
                }
            }
            before
        });
    }

    // Only calls what a signal handler may call: no memory, no locks.
    extern "C" fn handle(signal: c_int, info: *mut siginfo_t, context: *mut c_void) {
        let error = Error::last_os_error().raw_os_error();
        // SAFETY: the system passes both with `SA_SIGINFO`.
        let (code, address) = unsafe { ((*info).si_code, (*info).si_addr() as usize) };
        if !IS_DOWN.swap(true, Ordering::AcqRel) {
            tell(signal, address, program_counter(context));
        }
        let before = SIGNALS.iter().position(|known| *known == signal).zip(BEFORE.get());
        // SAFETY: what was there before, or the system's own way, which ends the process.
        unsafe {
            let usual: sigaction = zeroed();
            sigaction(signal, before.map_or(&usual, |(index, before)| &before[index]), null_mut());
            // A faulty instruction runs again after this and ends up there. What somebody sent doesn't come again by itself.
            if is_sent(code) && signal != SIGABRT {
                libc::raise(signal);
            }
        }
        set_error(error.unwrap_or_default());
    }

    fn tell(signal: c_int, address: usize, code: usize) {
        let name = match signal {
            SIGSEGV => "memory that isn't there (SIGSEGV)",
            SIGBUS => "memory that can't be reached (SIGBUS)",
            SIGILL => "illegal instruction (SIGILL)",
            SIGFPE => "wrong calculation (SIGFPE)",
            SIGABRT => "gave up (SIGABRT)",
            _ => "stopped (SIGTRAP)",
        };
        let mut line = Line::new();
        let _ = write!(line, "{CRASHED}{name}");
        if matches!(signal, SIGSEGV | SIGBUS) {
            let _ = write!(line, " at {address:#x}");
        }
        let _ = line.write_str(" in ");
        modules::place(&mut line, code);
        let _ = writeln!(line, ", {}", seconds());
        write(line.bytes());
    }

    #[cfg(target_os = "linux")]
    fn is_sent(code: c_int) -> bool {
        code <= 0
    }

    #[cfg(not(target_os = "linux"))]
    fn is_sent(code: c_int) -> bool {
        code <= 0 || code == SI_USER
    }

    #[cfg(target_os = "linux")]
    fn set_error(error: c_int) {
        // SAFETY: the address of this thread's own number.
        unsafe { *libc::__errno_location() = error };
    }

    #[cfg(not(target_os = "linux"))]
    fn set_error(error: c_int) {
        // SAFETY: the address of this thread's own number.
        unsafe { *libc::__error() = error };
    }

    fn program_counter(context: *mut c_void) -> usize {
        let context = context.cast::<libc::ucontext_t>();
        // SAFETY: the system passes the registers of the thread with `SA_SIGINFO`.
        #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
        return unsafe { (*context).uc_mcontext.gregs[libc::REG_RIP as usize] as usize };
        // SAFETY: as above.
        #[cfg(all(target_os = "linux", target_arch = "aarch64"))]
        return unsafe { (*context).uc_mcontext.pc as usize };
        // SAFETY: as above, behind a pointer of the system's.
        #[cfg(all(target_vendor = "apple", target_arch = "aarch64"))]
        return unsafe { (*(*context).uc_mcontext).__ss.__pc as usize };
        // SAFETY: as above.
        #[cfg(all(target_vendor = "apple", target_arch = "x86_64"))]
        return unsafe { (*(*context).uc_mcontext).__ss.__rip as usize };
    }
}
