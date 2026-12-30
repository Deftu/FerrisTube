#[path = "unix.rs"]
mod unix;

use std::fs::{canonicalize, read, read_dir, read_link, read_to_string};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio, id};
use std::thread::sleep;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use ferristube_links_sys::Program;
use libc::{SIGKILL, SIGTERM, kill};

pub use self::unix::pass_pipes;

const LOOK_EVERY: Duration = Duration::from_millis(100);
// What a browser gives the processes that it starts for itself, which end with it.
const HELPERS: [&str; 2] = ["--type=", "-contentproc"];

// The browser is in a group of its own, with everything it starts. For a Flatpak, that's also what holds its sandbox.
pub struct Running {
    first: Child,
    program: PathBuf,
    profile: String,
}

impl Running {
    pub fn start(program: &Program, arguments: &[String], profile: &Path) -> Result<Self> {
        let mut browser = program.command(profile);
        browser.args(arguments).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).process_group(0);
        let program = canonicalize(&program.path).context("the browser is gone")?;
        let profile = super::text(profile)?.to_owned();
        let first = browser.spawn().context("starting the browser")?;
        Ok(Self { first, program, profile })
    }

    pub fn is_open(&mut self) -> bool {
        // Whoever has ended stays in the group until somebody asks.
        let is_running = matches!(self.first.try_wait(), Ok(None));
        is_running || self.signal(0)
    }

    // Asks it to end, so that it writes down what it knows.
    pub fn close(&mut self, patience: Duration) {
        let browsers = self.browsers();
        for browser in &browsers {
            // SAFETY: it has no conditions. A process that is gone only makes it fail.
            unsafe { kill(*browser, SIGTERM) };
        }
        if browsers.is_empty() {
            self.signal(SIGTERM);
        }
        let start = Instant::now();
        while self.is_open() && start.elapsed() < patience {
            sleep(LOOK_EVERY);
        }
        self.end();
    }

    // The browser itself, without what started it: a script, an AppImage or a sandbox. Those have the folder among their
    // arguments too, and would end the browser at once if they were asked to end.
    fn browsers(&self) -> Vec<i32> {
        let entries = read_dir("/proc").into_iter().flatten().flatten();
        let processes = entries.filter_map(|entry| entry.file_name().to_str()?.parse().ok());
        let own = id() as i32;
        let with_folder = processes.filter(|process| *process != own && self.has_folder(*process));
        let found: Vec<_> = with_folder.map(|process| (process, parent(process))).collect();
        let is_last = |process| found.iter().all(|(_, parent)| *parent != Some(process));
        let mut last: Vec<_> = found.iter().map(|(process, _)| *process).filter(|process| is_last(*process)).collect();
        // An AppImage goes on beside the browser, whose files it holds.
        if last.len() > 1 {
            last.retain(|process| read_link(format!("/proc/{process}/exe")).is_ok_and(|file| file != self.program));
        }
        last
    }

    fn has_folder(&self, process: i32) -> bool {
        let Ok(line) = read(format!("/proc/{process}/cmdline")) else { return false };
        let line = String::from_utf8_lossy(&line);
        let is_folder = |word: &str| word.strip_prefix("--user-data-dir=").unwrap_or(word) == self.profile;
        line.split('\0').any(is_folder)
            && !line.split('\0').any(|word| HELPERS.iter().any(|helper| word.starts_with(helper)))
    }

    fn end(&mut self) {
        self.signal(SIGKILL);
        let _ = self.first.wait();
    }

    fn signal(&self, signal: i32) -> bool {
        // SAFETY: it has no conditions. A group that is gone only makes it fail.
        unsafe { kill(-(self.first.id() as i32), signal) == 0 }
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.end();
    }
}

// The program's name comes before it in brackets, and can have any letters.
fn parent(process: i32) -> Option<i32> {
    let about = read_to_string(format!("/proc/{process}/stat")).ok()?;
    about.rsplit_once(')')?.1.split_whitespace().nth(1)?.parse().ok()
}

pub fn command(program: &Program, profile: &Path) -> Result<Command> {
    Ok(program.command(profile))
}
