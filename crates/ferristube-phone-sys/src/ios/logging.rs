use std::backtrace::Backtrace;
use std::ffi::{CString, c_char, c_int};
use std::panic::{set_hook, take_hook};

use log::{Level, LevelFilter, Log, Metadata, Record, set_logger, set_max_level};

use super::log_privacy::without_addresses;

// The system cuts each entry at about 1 KB.
const LONGEST: usize = 900;

const ERROR: c_int = 3;
const WARNING: c_int = 4;
const NOTICE: c_int = 5;

const USER: c_int = 1 << 3;
// Whoever starts the app from a Mac sees it too.
const ALSO_TO_STDERR: c_int = 0x20;

unsafe extern "C" {
    fn openlog(name: *const c_char, options: c_int, facility: c_int);
    fn syslog(priority: c_int, format: *const c_char, ...);
}

struct SystemLog;

// Into the phone's own log, which a Mac shows while the phone is connected.
pub fn start() {
    // SAFETY: the name is never freed.
    unsafe { openlog(c"FerrisTube".as_ptr(), ALSO_TO_STDERR, USER) };
    let previous = take_hook();
    set_hook(Box::new(move |info| {
        write(ERROR, &without_addresses(&format!("panic: {info}\n{}", Backtrace::force_capture())));
        previous(info);
    }));
    if set_logger(&SystemLog).is_ok() {
        set_max_level(LevelFilter::Info);
    }
}

impl Log for SystemLog {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        metadata.level() <= Level::Info
    }

    fn log(&self, record: &Record<'_>) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let priority = match record.level() {
            Level::Error => ERROR,
            Level::Warn => WARNING,
            _ => NOTICE,
        };
        write(priority, &without_addresses(&format!("{}: {}", record.target(), record.args())));
    }

    fn flush(&self) {}
}

fn write(priority: c_int, message: &str) {
    for line in message.lines() {
        let mut rest = line;
        while !rest.is_empty() {
            let (piece, after) = rest.split_at(rest.floor_char_boundary(LONGEST));
            let piece = CString::new(piece.replace('\0', " ")).unwrap_or_default();
            // SAFETY: both are strings that end with a zero, and the format takes exactly one.
            unsafe { syslog(priority, c"%s".as_ptr(), piece.as_ptr()) };
            rest = after;
        }
    }
}
