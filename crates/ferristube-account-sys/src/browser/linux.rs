#[path = "unix.rs"]
mod unix;

use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use libc::{SIGKILL, SIGTERM, kill};

pub use self::unix::pass_pipes;

const LOOK_EVERY: Duration = Duration::from_millis(100);

// The browser leads a group of its own, with everything it starts.
pub struct Running(Child);

impl Running {
    pub fn start(program: &Path, arguments: &[String], _: &Path) -> Result<Self> {
        let mut browser = Command::new(program);
        browser.args(arguments).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).process_group(0);
        Ok(Self(browser.spawn().context("starting the browser")?))
    }

    pub fn is_open(&mut self) -> bool {
        // Whoever has ended stays in the group until somebody asks.
        let is_running = matches!(self.0.try_wait(), Ok(None));
        is_running || self.signal(0)
    }

    // Asks it to end, so that it writes down what it knows.
    pub fn close(&mut self, patience: Duration) {
        self.signal(SIGTERM);
        let start = Instant::now();
        while self.is_open() && start.elapsed() < patience {
            sleep(LOOK_EVERY);
        }
        self.end();
    }

    fn end(&mut self) {
        self.signal(SIGKILL);
        let _ = self.0.wait();
    }

    fn signal(&self, signal: i32) -> bool {
        // SAFETY: it has no conditions. A group that is gone only makes it fail.
        unsafe { kill(-(self.0.id() as i32), signal) == 0 }
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.end();
    }
}

pub fn program_file(program: &Path) -> Result<PathBuf> {
    Ok(program.to_owned())
}
