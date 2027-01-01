use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::OnceLock;

use ferristube_log_sys::{CRASHED, last_end};
use jiff::Timestamp;

use crate::clean::clean;
use crate::files::{Start, read_head};

pub const ENDED: &str = "== ended";
// More than what a crash writes.
const END: u64 = 128 << 10;
const HEAD: u64 = 1 << 10;

static CRASH: OnceLock<Option<Crash>> = OnceLock::new();

// How the start before this one ended, if that was a crash.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Crash {
    pub version: String,
    pub why: String,
}

// Nothing as well if the log hasn't looked yet, which takes it a moment after the start. Each start only looks at the one
// right before it, so a crash is told once.
pub fn last_crash() -> Option<&'static Crash> {
    CRASH.get()?.as_ref()
}

// The version that ran the last time.
pub fn look_back(starts: &[Start]) -> Option<String> {
    let last = starts.first();
    let head = last.and_then(|last| read(last.parts().next()?, SeekFrom::Start(0), HEAD));
    let Some((version, started)) = head.as_deref().and_then(|head| read_head(head.lines().next()?)) else {
        let _ = CRASH.set(None);
        return None;
    };
    let why = last.and_then(why).or_else(|| told_by_system(started));
    if let Some(why) = &why {
        log::warn!("the last start, with version {version}, crashed: {why}");
    }
    let _ = CRASH.set(why.map(|why| Crash { version: version.clone(), why }));
    Some(version)
}

fn why(start: &Start) -> Option<String> {
    let part = start.parts().next_back()?;
    let text = read(part, SeekFrom::End(-(END as i64)), END).or_else(|| read(part, SeekFrom::Start(0), END))?;
    let mut lines = text.lines();
    let why = lines.find_map(|line| line.strip_prefix(CRASHED))?;
    // Someone else caught it, and the app went on.
    (!lines.any(|line| line == ENDED)).then(|| why.to_owned())
}

fn told_by_system(started: Timestamp) -> Option<String> {
    let end = last_end().filter(|end| end.at >= started)?;
    let why = clean(&end.why).into_owned();
    if !end.is_crash {
        log::info!("the last start ended: {why}");
    }
    end.is_crash.then_some(why)
}

fn read(path: &Path, from: SeekFrom, most: u64) -> Option<String> {
    let mut file = File::open(path).ok()?;
    file.seek(from).ok()?;
    let mut bytes = Vec::new();
    file.take(most).read_to_end(&mut bytes).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}
