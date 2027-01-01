// Adapted from Aeri (GPL-3.0-only). See THIRD-PARTY.md.

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::io::{self, BufRead, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::process::{ChildStdin, Command, Stdio};
use std::sync::Arc;
use std::sync::mpsc::{Sender, channel};
use std::time::Duration;
use std::{env, fs, thread};

use anyhow::{Context, Result, bail};
use ferristube_account_sys::{
    Order, WINDOW_IS_IN_APP, lacks_libraries, sign_in as show_page, sign_in_with, window_program,
};
pub use ferristube_account_sys::{WINDOW_NEEDS, WINDOW_TAKES_PASSKEYS};
use ferristube_links_sys::{Engine, Program};
pub use ferristube_sign_in_page::SignIn;
use ferristube_sign_in_page::{Offer, SignInPage, WindowRequest, read, run_window, say};
use parking_lot::Mutex;
use tokio::sync::oneshot;

const BROWSER_FLAG: &str = "--sign-in-browser";
const FIREFOX: &str = "firefox";
const FINISH: &str = "finish";

// A late cleanup must not delete the profile of a new sign-in. The app only ever uses a few folders.
static PROFILES: Mutex<BTreeMap<PathBuf, Arc<Mutex<()>>>> = Mutex::new(BTreeMap::new());

fn turn(profile: &Path) -> Arc<Mutex<()>> {
    PROFILES.lock().entry(profile.to_owned()).or_default().clone()
}

#[derive(Clone, Debug)]
pub enum Way {
    // With the name of the browser to offer above the page.
    Window { browser: Option<String> },
    Browser(Program),
}

// Steers a sign-in that's under way.
#[derive(Clone, Default)]
pub struct Remote(Arc<Mutex<Line>>);

#[derive(Default)]
struct Line {
    is_cancelled: bool,
    // The system closes it when the app ends, even in a crash, and the sign-in ends with it.
    child: Option<ChildStdin>,
}

impl Remote {
    // Takes whoever is signed in to the browser now.
    pub fn finish(&self) {
        if let Some(child) = &mut self.0.lock().child
            && let Err(error) = writeln!(child, "{FINISH}")
        {
            log::warn!("the sign-in doesn't listen any more: {error}");
        }
    }

    pub fn cancel(&self) {
        let mut line = self.0.lock();
        line.is_cancelled = true;
        line.child = None;
    }

    fn is_cancelled(&self) -> bool {
        self.0.lock().is_cancelled
    }
}

pub async fn sign_in(way: Way, profile: PathBuf, remote: Remote) -> Result<SignIn> {
    let (reply, answer) = oneshot::channel();
    let ask = move || {
        if WINDOW_IS_IN_APP { show_page(SignInPage::google(profile, None)) } else { wait_for(&way, &profile, &remote) }
    };
    // Not one of the runtime's blocking threads: the app would wait for it before it exits.
    thread::Builder::new().name("sign-in".into()).spawn(move || reply.send(ask()))?;
    answer.await.context("the sign-in stopped")?
}

// The window can't share a process with GPUI, and the browser has to end when the app does. So both get a process of
// their own.
fn wait_for(way: &Way, profile: &Path, remote: &Remote) -> Result<SignIn> {
    let turn = turn(profile);
    let _guard = turn.lock();
    if remote.is_cancelled() {
        return Ok(SignIn::Cancelled);
    }
    forget_profile(profile)?;
    let mut child = command(way, profile)?;
    let mut child = match child.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn() {
        Err(error) if error.kind() == ErrorKind::NotFound && matches!(way, Way::Window { .. }) => {
            return Ok(SignIn::NoWindow);
        }
        child => child.context("starting the sign-in")?,
    };
    {
        let mut line = remote.0.lock();
        line.child = child.stdin.take().filter(|_| !line.is_cancelled);
    }
    let output = child.wait_with_output().context("waiting for the sign-in")?;
    if let Err(error) = forget_profile(profile) {
        log::warn!("the folder of the sign-in window stays: {error:#}");
    }
    if remote.is_cancelled() {
        return Ok(SignIn::Cancelled);
    }

    let text = String::from_utf8(output.stdout).context("reading the sign-in result")?;
    match read(&text)? {
        Some(answer) => Ok(answer),
        None if lacks_libraries(output.status) => Ok(SignIn::NoWindow),
        None => bail!("the sign-in ended unexpectedly ({})", output.status),
    }
}

fn command(way: &Way, profile: &Path) -> Result<Command> {
    Ok(match way {
        Way::Window { browser } => {
            let offer = browser.as_ref().map(|browser| Offer {
                text: if WINDOW_TAKES_PASSKEYS {
                    "Passkey not working here?".into()
                } else {
                    "Passkeys don't work in this window.".into()
                },
                button: format!("Use {browser}"),
            });
            let mut window = Command::new(window_program()?);
            window.args(WindowRequest { profile: profile.to_owned(), offer }.arguments());
            window
        }
        Way::Browser(program) => {
            let mut browser = Command::new(env::current_exe()?);
            browser.arg(BROWSER_FLAG).arg(profile).args(arguments(program));
            browser
        }
    })
}

// What this process was started for, if it isn't the app.
pub enum Request {
    Window(WindowRequest),
    Browser { profile: PathBuf, program: Program },
}

pub fn sign_in_request(args: impl IntoIterator<Item = OsString>) -> Option<Request> {
    let args: Vec<_> = args.into_iter().collect();
    if let Some(window) = WindowRequest::read(args.iter().cloned()) {
        return Some(Request::Window(window));
    }
    let mut args = args.into_iter().skip(1);
    if args.next()? != BROWSER_FLAG {
        return None;
    }
    let profile = args.next()?.into();
    let engine = if args.next()? == FIREFOX { Engine::Firefox } else { Engine::Chromium };
    let path = args.next()?.into();
    let flatpak = args.filter_map(|word| word.into_string().ok()).collect();
    Some(Request::Browser { profile, program: Program { name: String::new(), engine, path, flatpak } })
}

fn arguments(program: &Program) -> impl Iterator<Item = &OsStr> {
    let engine = match program.engine {
        Engine::Firefox => FIREFOX,
        Engine::Chromium => "chromium",
    };
    [engine.as_ref(), program.path.as_ref()].into_iter().chain(program.flatpak.iter().map(AsRef::as_ref))
}

pub fn run_sign_in(request: Request) {
    let (profile, program) = match request {
        Request::Window(window) => return run_window(window, show_page),
        Request::Browser { profile, program } => (profile, program),
    };
    let (orders, given) = channel();
    thread::spawn(move || pass_on(&orders));
    let result = sign_in_with(&program, &SignInPage::google(profile.clone(), None), &given);
    // The app does it too, unless it's gone.
    let _ = forget_profile(&profile);
    say(result);
}

fn pass_on(orders: &Sender<Order>) {
    for line in io::stdin().lock().lines().map_while(Result::ok) {
        if line == FINISH {
            let _ = orders.send(Order::Finish);
        }
    }
    let _ = orders.send(Order::Cancel);
}

// Blocks. A profile can hold a signed-in session, and is left behind if the app ends before its window.
pub fn delete_leftover_profile(profile: &Path) {
    let turn = turn(profile);
    let _guard = turn.lock();
    if let Err(error) = forget_profile(profile) {
        log::warn!("the folder of an earlier sign-in window stays: {error:#}");
    }
}

// The browser's processes can hold its files for a moment after the window closes. Moving the folder
// fails while anything in it is open, so the profile of another window is never half deleted.
fn forget_profile(profile: &Path) -> Result<()> {
    let old = profile.with_extension("old");
    let forget = || {
        unless_missing(fs::remove_dir_all(&old))?;
        unless_missing(fs::rename(profile, &old))?;
        unless_missing(fs::remove_dir_all(&old))
    };
    for _ in 1..10 {
        if forget().is_ok() {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(500));
    }
    forget().context("deleting the sign-in's profile")
}

fn unless_missing(result: io::Result<()>) -> io::Result<()> {
    result.or_else(|error| if error.kind() == ErrorKind::NotFound { Ok(()) } else { Err(error) })
}
