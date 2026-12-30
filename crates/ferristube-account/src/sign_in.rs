// Adapted from Aeri (GPL-3.0-only). See THIRD-PARTY.md.

use std::ffi::{OsStr, OsString};
use std::io::{self, BufRead, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::process::{self, ChildStdin, Command, Stdio};
use std::sync::Arc;
use std::sync::mpsc::{Sender, channel};
use std::time::Duration;
use std::{env, fs, thread};

use anyhow::{Context, Result, bail};
use ferristube_account_sys::{Offer, Order, SignInPage};
pub use ferristube_account_sys::{SignIn, WINDOW_TAKES_PASSKEYS};
use ferristube_links_sys::{Engine, Program};
use parking_lot::Mutex;
use tokio::sync::oneshot;

const WINDOW_FLAG: &str = "--sign-in-window";
const BROWSER_FLAG: &str = "--sign-in-browser";
const FIREFOX: &str = "firefox";
const FINISH: &str = "finish";
const START: &str =
    "https://accounts.google.com/ServiceLogin?service=youtube&continue=https%3A%2F%2Fwww.youtube.com%2F";
const LANDING: &str = "https://www.youtube.com/";

// A late cleanup must not delete the profile of a new sign-in.
static PROFILE: Mutex<()> = Mutex::new(());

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
    // Not one of the runtime's blocking threads: the app would wait for it before it exits.
    thread::Builder::new().name("sign-in".into()).spawn(move || reply.send(wait_for(&way, &profile, &remote)))?;
    answer.await.context("the sign-in stopped")?
}

// The window can't share a process with GPUI, and the browser has to end when the app does. So the app starts itself
// again for both.
fn wait_for(way: &Way, profile: &Path, remote: &Remote) -> Result<SignIn> {
    let _guard = PROFILE.lock();
    if remote.is_cancelled() {
        return Ok(SignIn::Cancelled);
    }
    forget_profile(profile)?;
    let mut child = Command::new(env::current_exe()?);
    match way {
        Way::Window { browser } => child.arg(WINDOW_FLAG).arg(profile).args(browser),
        Way::Browser(program) => child.arg(BROWSER_FLAG).arg(profile).args(argument(program)),
    };
    let mut child = child
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .context("starting the sign-in")?;
    {
        let mut line = remote.0.lock();
        line.child = child.stdin.take().filter(|_| !line.is_cancelled);
    }
    let output = child.wait_with_output().context("waiting for the sign-in")?;
    if let Err(error) = forget_profile(profile) {
        log::warn!("{error:#}");
    }
    if remote.is_cancelled() {
        return Ok(SignIn::Cancelled);
    }

    let text = String::from_utf8(output.stdout).context("reading the sign-in result")?;
    let answer = text.lines().last().unwrap_or_default();
    match answer.split_once(' ').unwrap_or((answer, "")) {
        ("cookies", cookies) => Ok(SignIn::Cookies(cookies.to_owned())),
        ("cancelled", _) => Ok(SignIn::Cancelled),
        ("browser", _) => Ok(SignIn::UseBrowser),
        ("early", _) => Ok(SignIn::ClosedEarly),
        ("failed", reason) => bail!("{reason}"),
        _ => bail!("the sign-in ended unexpectedly ({})", output.status),
    }
}

// What this process was started for, if it isn't the app.
pub struct Request {
    profile: PathBuf,
    way: Way,
}

pub fn sign_in_request(args: impl IntoIterator<Item = OsString>) -> Option<Request> {
    let mut args = args.into_iter().skip(1);
    let flag = args.next()?;
    if flag != WINDOW_FLAG && flag != BROWSER_FLAG {
        return None;
    }
    let profile = args.next()?.into();
    let way = if flag == WINDOW_FLAG {
        Way::Window { browser: args.next().and_then(|name| name.into_string().ok()) }
    } else {
        let engine = if args.next()? == FIREFOX { Engine::Firefox } else { Engine::Chromium };
        Way::Browser(Program { name: String::new(), engine, path: args.next()?.into() })
    };
    Some(Request { profile, way })
}

fn argument(program: &Program) -> [&OsStr; 2] {
    let engine = match program.engine {
        Engine::Firefox => FIREFOX,
        Engine::Chromium => "chromium",
    };
    [engine.as_ref(), program.path.as_ref()]
}

pub fn run_sign_in(request: Request) {
    let Request { profile, way } = request;
    let mut page = SignInPage {
        title: "Sign in to YouTube".into(),
        start: START.into(),
        landing: LANDING.into(),
        proof_cookie: "SAPISID".into(),
        profile: profile.clone(),
        offer: None,
    };
    let result = match way {
        Way::Window { browser } => {
            page.offer = browser.map(|browser| Offer {
                text: if WINDOW_TAKES_PASSKEYS {
                    "Passkey not working here?".into()
                } else {
                    "Passkeys don't work in this window.".into()
                },
                button: format!("Use {browser}"),
            });
            thread::spawn(|| {
                let _ = io::copy(&mut io::stdin(), &mut io::sink());
                process::exit(0);
            });
            ferristube_account_sys::sign_in(page)
        }
        Way::Browser(program) => {
            let (orders, given) = channel();
            thread::spawn(move || pass_on(&orders));
            let result = ferristube_account_sys::sign_in_with(&program, &page, &given);
            // The app does it too, unless it's gone.
            let _ = forget_profile(&profile);
            result
        }
    };
    let answer = match result {
        Ok(SignIn::Cookies(cookies)) => format!("cookies {cookies}"),
        Ok(SignIn::Cancelled) => "cancelled".into(),
        Ok(SignIn::UseBrowser) => "browser".into(),
        Ok(SignIn::ClosedEarly) => "early".into(),
        Err(error) => format!("failed {error:#}").replace('\n', " "),
    };
    // Nobody reads it if the app is gone.
    let _ = writeln!(io::stdout(), "{answer}");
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
    let _guard = PROFILE.lock();
    if let Err(error) = forget_profile(profile) {
        log::warn!("{error:#}");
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
