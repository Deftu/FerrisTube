use std::fs::{File, read, read_dir, remove_file};
use std::io::{Result, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use ferristube_log_sys::{catch_crashes, keep_private, open_private, private_folder};
use jiff::{Timestamp, ToSpan, ZonedDateTime};

const NAME: &str = "ferristube-";
const ENDING: &str = ".log";
// The beginning stays, as it says how everything was set up. After it, two smaller parts take turns.
const FIRST_PART: u64 = 1_000_000;
const NEXT_PART: u64 = 500_000;
const ONE_START: u64 = FIRST_PART + 2 * NEXT_PART;
// With the running one.
const STARTS: usize = 5;
const TOGETHER: u64 = STARTS as u64 * ONE_START;
const TRY_AGAIN: Duration = Duration::from_secs(60);
// In each file that has IDs of videos and channels, before the first one.
pub const DETAILED: &str = "== detailed: \"Detailed logging\" is on\n";

// All files of one start, in order.
pub struct Start {
    stem: String,
    parts: Vec<(u32, PathBuf)>,
    bytes: u64,
    changed: SystemTime,
}

impl Start {
    pub fn parts(&self) -> impl DoubleEndedIterator<Item = &Path> {
        self.parts.iter().map(|(_, path)| path.as_path())
    }
}

// What all parts of a start share, and which one it is.
fn parse(name: &str) -> Option<(&str, u32)> {
    let stem = name.strip_suffix(ENDING).filter(|stem| stem.starts_with(NAME))?;
    match stem.split_once('.') {
        Some((stem, part)) => Some((stem, part.parse().ok()?)),
        None => Some((stem, 1)),
    }
}

// The newest one first.
pub fn starts(folder: &Path) -> Vec<Start> {
    let mut found: Vec<Start> = Vec::new();
    for entry in read_dir(folder).into_iter().flatten().flatten() {
        let (name, Ok(about)) = (entry.file_name(), entry.metadata()) else { continue };
        let Some((stem, part)) = name.to_str().and_then(parse).filter(|_| about.is_file()) else { continue };
        let index = found.iter().position(|start| start.stem == stem).unwrap_or_else(|| {
            found.push(Start { stem: stem.to_owned(), parts: Vec::new(), bytes: 0, changed: SystemTime::UNIX_EPOCH });
            found.len() - 1
        });
        let start = &mut found[index];
        start.parts.push((part, entry.path()));
        start.bytes += about.len();
        start.changed = start.changed.max(about.modified().unwrap_or(SystemTime::UNIX_EPOCH));
    }
    found.iter_mut().for_each(|start| start.parts.sort());
    // A name has the time of the start, which decides where a disk doesn't count fractions of a second.
    found.sort_by(|a, b| (b.changed, &b.stem).cmp(&(a.changed, &a.stem)));
    found
}

// Leaves room for the start that begins now.
pub fn forget_old(starts: &mut Vec<Start>) {
    let mut room = TOGETHER - ONE_START;
    let mut kept = 0;
    starts.retain(|start| {
        let fits = kept + 1 < STARTS && start.bytes <= room;
        if fits {
            kept += 1;
            room -= start.bytes;
            start.parts().for_each(keep_private);
        } else {
            // One that somebody has open goes the next time.
            start.parts().for_each(|part| drop(remove_file(part)));
        }
        fits
    });
}

pub fn has_details(part: &Path) -> bool {
    read(part).is_ok_and(|bytes| is_marked(&String::from_utf8_lossy(&bytes)))
}

pub fn is_marked(text: &str) -> bool {
    text.lines().any(|line| line == DETAILED.trim_end())
}

// What the running start writes into.
pub struct Files {
    folder: PathBuf,
    stem: String,
    // Goes first into the first one.
    head: String,
    part: u32,
    written: u64,
    file: Option<File>,
    try_again: Option<Instant>,
    // Lines that the disk didn't take.
    lost: u32,
    has_told: bool,
    // This part says that it has IDs.
    is_marked: bool,
}

impl Files {
    pub fn new(folder: PathBuf, head: String, now: &ZonedDateTime) -> Self {
        let stem = |now: &ZonedDateTime| format!("{NAME}{}", now.strftime("%Y-%m-%d-%H-%M-%S"));
        let is_free = |now: &ZonedDateTime| !folder.join(format!("{}{ENDING}", stem(now))).exists();
        let free = (0..STARTS as i64).filter_map(|second| now.checked_add(second.seconds()).ok()).find(is_free);
        let stem = stem(free.as_ref().unwrap_or(now));
        Self {
            folder,
            stem,
            head,
            part: 1,
            written: 0,
            file: None,
            try_again: None,
            lost: 0,
            has_told: false,
            is_marked: false,
        }
    }

    fn path(&self, part: u32) -> PathBuf {
        let name = if part == 1 { format!("{}{ENDING}", self.stem) } else { format!("{}.{part}{ENDING}", self.stem) };
        self.folder.join(name)
    }

    // So many lines. Never fails: what the disk doesn't take is only counted.
    pub fn write(&mut self, text: &str, lines: u32, has_details: bool) {
        let limit = if self.part == 1 { FIRST_PART } else { NEXT_PART };
        if self.written > 0 && self.written + text.len() as u64 > limit {
            self.file = None;
            self.written = 0;
            self.is_marked = false;
            self.part += 1;
            if self.part > 3 {
                let _ = remove_file(self.path(self.part - 2));
            }
        }
        if self.try_again.is_some_and(|again| Instant::now() < again) {
            self.lost += lines;
            return;
        }
        match self.try_write(text, has_details) {
            Ok(()) => (self.try_again, self.lost, self.has_told) = (None, 0, false),
            Err(error) => {
                self.lost += lines;
                self.file = None;
                self.try_again = Some(Instant::now() + TRY_AGAIN);
                if !self.has_told {
                    self.has_told = true;
                    log::warn!("the log's file can't be written: {error}");
                }
            }
        }
    }

    fn try_write(&mut self, text: &str, has_details: bool) -> Result<()> {
        let mut file = match self.file.take() {
            Some(file) => file,
            None => self.open()?,
        };
        if self.lost > 0 {
            // The last one before may have been cut in the middle.
            let missing = format!("\n{} lines are missing here, as the disk didn't take them\n", self.lost);
            file.write_all(missing.as_bytes())?;
            self.written += missing.len() as u64;
        }
        if has_details && !self.is_marked {
            file.write_all(DETAILED.as_bytes())?;
            self.is_marked = true;
        }
        file.write_all(text.as_bytes())?;
        self.written += text.len() as u64;
        self.file = Some(file);
        Ok(())
    }

    fn open(&mut self) -> Result<File> {
        private_folder(&self.folder)?;
        let mut file = open_private(&self.path(self.part))?;
        if self.part == 1 && file.metadata()?.len() == 0 {
            file.write_all(self.head.as_bytes())?;
            self.written = self.head.len() as u64;
        }
        if let Ok(file) = file.try_clone() {
            catch_crashes(file);
        }
        Ok(file)
    }
}

// The first line of each file.
pub fn head(version: &str, package: &str, now: &ZonedDateTime) -> String {
    format!(
        "FerrisTube {version} ({package}), started {} ({})\n",
        now.timestamp(),
        now.strftime("%Y-%m-%d %H:%M:%S %:z")
    )
}

pub fn read_head(line: &str) -> Option<(String, Timestamp)> {
    let (version, rest) = line.strip_prefix("FerrisTube ")?.split_once(' ')?;
    let (_, started) = rest.split_once("started ")?;
    Some((version.to_owned(), started.split(' ').next()?.parse().ok()?))
}
