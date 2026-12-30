#[path = "unix.rs"]
mod unix;

use std::fs::read_dir;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use ferristube_links_sys::Program;
use libc::{SIGKILL, SIGTERM, kill};

pub use self::unix::pass_pipes;

const LOOK_EVERY: Duration = Duration::from_millis(200);
// What a browser gives the processes that it starts for itself, which end with it.
const HELPERS: [&str; 2] = ["--type=", "-contentproc"];

pub struct Running {
    // Waits for as long as the browser runs.
    opener: Child,
    profile: String,
}

impl Running {
    // Through the system's own opener. What an app starts itself has that app's permissions, and without the one for
    // Bluetooth, a browser can't use the passkeys of a phone.
    pub fn start(program: &Program, arguments: &[String], profile: &Path) -> Result<Self> {
        let profile = profile.to_str().context("the folder's path isn't text")?.to_owned();
        let mut opener = Command::new("/usr/bin/open");
        opener.args(["-n", "-W", "-a"]).arg(&program.path).arg("--args").args(arguments);
        opener.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        Ok(Self { opener: opener.spawn().context("starting the browser")?, profile })
    }

    // Apps go on there after their last window has closed, so this is true until the browser is quit.
    pub fn is_open(&mut self) -> bool {
        matches!(self.opener.try_wait(), Ok(None))
    }

    // Asks it to quit, so that it writes down what it knows.
    pub fn close(&mut self, patience: Duration) {
        for browser in self.processes(|command| !HELPERS.iter().any(|helper| command.contains(helper))) {
            signal(browser, SIGTERM);
        }
        let start = Instant::now();
        while !self.processes(|_| true).is_empty() && start.elapsed() < patience {
            sleep(LOOK_EVERY);
        }
        self.end();
    }

    fn end(&mut self) {
        for process in self.processes(|_| true) {
            signal(process, SIGKILL);
        }
        let _ = self.opener.kill();
        let _ = self.opener.wait();
    }

    // Everything that was started with the folder, except for the opener and this process.
    fn processes(&self, is_wanted: impl Fn(&str) -> bool) -> Vec<i32> {
        let list = Command::new("/bin/ps").args(["-axww", "-o", "pid=,command="]).stdin(Stdio::null()).output();
        let Ok(list) = list else { return Vec::new() };
        let own = [self.opener.id(), std::process::id()].map(|id| id as i32);
        let list = String::from_utf8_lossy(&list.stdout);
        let ours = list.lines().filter(|line| line.contains(&self.profile));
        let ours = ours.filter_map(|line| line.trim_start().split_once(' '));
        let ids = ours.filter(|(_, command)| is_wanted(command)).filter_map(|(id, _)| id.parse().ok());
        ids.filter(|id| !own.contains(id)).collect()
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.end();
    }
}

fn signal(process: i32, signal: i32) {
    // SAFETY: it has no conditions. A process that is gone only makes it fail.
    unsafe { kill(process, signal) };
}

pub fn command(program: &Program, _: &Path) -> Result<Command> {
    Ok(Command::new(program_file(&program.path)?))
}

// Inside the app's folder, usually with the same name.
fn program_file(app: &Path) -> Result<PathBuf> {
    let folder = app.join("Contents/MacOS");
    let usual = folder.join(app.file_stem().context("the browser has no name")?);
    if usual.is_file() {
        return Ok(usual);
    }
    let mut files = read_dir(&folder).context("the browser is gone")?.flatten().map(|entry| entry.path());
    files.find(|file| file.is_file()).context("the browser has no program")
}
