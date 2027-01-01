use std::backtrace::Backtrace as StdBacktrace;
use std::fmt::Write;
use std::panic::{PanicHookInfo, set_hook, take_hook};
use std::path::Path;
use std::thread::{ThreadId, current};
use std::time::Duration;

use backtrace::{resolve_frame, trace};
use ferristube_log_sys::{CRASHED, place_of, write_now};
use jiff::ZonedDateTime;

use crate::clean::clean;
use crate::logger::flush;
use crate::writer::indent;

const PATIENCE: Duration = Duration::from_millis(500);
const FRAMES: usize = 64;
// What Rust says right before it ends the program.
const LAST_WORDS: [&str; 2] = ["cannot unwind", "during cleanup"];

// To be called on the main thread. What was there before still hears of a panic too.
pub fn watch() {
    let (main, previous) = (current().id(), take_hook());
    set_hook(Box::new(move |info| {
        tell(info, main);
        previous(info);
    }));
}

fn tell(info: &PanicHookInfo<'_>, main: ThreadId) {
    let thread = current();
    let message = info.payload_as_str().unwrap_or("no message");
    let place =
        info.location().map(|place| format!("{}:{}", short(place.file().as_ref()), place.line())).unwrap_or_default();
    let name = thread.name().unwrap_or("without a name");
    let is_end = thread.id() == main || LAST_WORDS.iter().any(|words| message.contains(words));
    let what = format!("panic in the thread {name}, {place}: {message}");
    let mut text = String::new();
    if is_end {
        text.push_str(CRASHED);
    } else {
        text.push_str("== panic: ");
    }
    indent(&mut text, &clean(&what));
    let _ = writeln!(text, ", {}", ZonedDateTime::now().strftime("%Y-%m-%d %H:%M:%S %:z"));
    text.push_str(&clean(&frames()));
    // What led to it comes first. The writer itself can't be waited for.
    if name != "log" {
        flush(PATIENCE);
    }
    if !write_now(text.as_bytes()) {
        log::error!("{what}\n{}", StdBacktrace::force_capture());
    }
}

// Without the symbols of the build, a name is missing, and the module with the offset finds it later.
fn frames() -> String {
    let (mut text, mut number) = (String::new(), 0);
    trace(|frame| {
        let address = frame.ip() as usize;
        let _ = match place_of(address) {
            Some((module, offset)) => write!(text, "    {number}: {module}+{offset:#x}"),
            None => write!(text, "    {number}: {address:#x}"),
        };
        resolve_frame(frame, |symbol| {
            if let Some(name) = symbol.name() {
                let _ = write!(text, "  {name:#}");
            }
            if let (Some(file), Some(line)) = (symbol.filename(), symbol.lineno()) {
                let _ = write!(text, " ({}:{line})", short(file));
            }
        });
        text.push('\n');
        number += 1;
        number < FRAMES
    });
    text
}

// From the folder of the crate on. What is before it only tells about the computer that built this.
fn short(file: &Path) -> String {
    let parts: Vec<_> = file.iter().map(|part| part.to_string_lossy()).collect();
    let source = parts.iter().rposition(|part| part == "src").unwrap_or(0);
    parts[source.saturating_sub(1)..].join("/")
}
