#[cfg(target_vendor = "apple")]
#[path = "machine/apple.rs"]
mod system;
#[cfg(any(target_os = "linux", target_os = "android"))]
#[path = "machine/linux.rs"]
mod system;
#[cfg(windows)]
#[path = "machine/windows.rs"]
mod system;

use std::env::consts::ARCH;
use std::thread::available_parallelism;

use sys_locale::get_locales;

// What the app runs on, as names and values for people to read. Nothing in it is about a person. Blocks for a moment.
pub fn machine() -> Vec<(&'static str, String)> {
    let threads = available_parallelism().map_or(0, usize::from);
    let processor = system::processor().unwrap_or_else(|| "unknown".into());
    let mut facts = vec![
        ("System", system::name()),
        ("Processor", format!("{}, {threads} threads, built for {ARCH}", processor.trim())),
    ];
    facts.extend(system::memory().map(|bytes| ("Memory", format!("{:.1} GB", bytes as f64 / f64::from(1 << 30)))));
    facts.push(("Language", get_locales().take(3).collect::<Vec<_>>().join(", ")));
    facts
}
