// Adapted from Aeri (GPL-3.0-only). See THIRD-PARTY.md.

use std::ffi::OsString;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::process::{self, Command, Stdio};
use std::time::Duration;
use std::{env, fs, thread};

use anyhow::{Context, Result, bail};
pub use ferristube_account_sys::SignIn;
use ferristube_account_sys::SignInPage;
use parking_lot::Mutex;
use tokio::sync::oneshot;

const FLAG: &str = "--sign-in-window";
const START: &str =
    "https://accounts.google.com/ServiceLogin?service=youtube&continue=https%3A%2F%2Fwww.youtube.com%2F";
const LANDING: &str = "https://www.youtube.com/";

// A late cleanup must not delete the profile of a new window.
static PROFILE: Mutex<()> = Mutex::new(());

pub async fn open_window(profile: PathBuf) -> Result<SignIn> {
    let (reply, answer) = oneshot::channel();
    // Not one of the runtime's blocking threads: the app would wait for it before it exits.
    thread::Builder::new().name("sign-in".into()).spawn(move || reply.send(wait_for_window(&profile)))?;
    answer.await.context("the sign-in stopped")?
}

// The sign-in window can't share a process with GPUI, so the app starts itself again for it.
fn wait_for_window(profile: &Path) -> Result<SignIn> {
    let _guard = PROFILE.lock();
    forget_profile(profile)?;
    let mut child = Command::new(env::current_exe()?)
        .arg(FLAG)
        .arg(profile)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .context("starting the sign-in window")?;
    // The system closes it when the app ends, even in a crash, and the window closes with it.
    let lifeline = child.stdin.take();
    let output = child.wait_with_output().context("waiting for the sign-in window")?;
    drop(lifeline);
    if let Err(error) = forget_profile(profile) {
        log::warn!("{error:#}");
    }

    let text = String::from_utf8(output.stdout).context("reading the sign-in result")?;
    let answer = text.lines().last().unwrap_or_default();
    match answer.split_once(' ').unwrap_or((answer, "")) {
        ("cookies", cookies) => Ok(SignIn::Cookies(cookies.to_owned())),
        ("cancelled", _) => Ok(SignIn::Cancelled),
        ("failed", reason) => bail!("{reason}"),
        _ => bail!("the sign-in window closed unexpectedly ({})", output.status),
    }
}

pub fn window_request(args: impl IntoIterator<Item = OsString>) -> Option<PathBuf> {
    let mut args = args.into_iter().skip(1);
    (args.next()? == FLAG).then(|| args.next()).flatten().map(PathBuf::from)
}

pub fn run_window(profile: PathBuf) {
    thread::spawn(|| {
        let _ = io::copy(&mut io::stdin(), &mut io::sink());
        process::exit(0);
    });
    let page = SignInPage {
        title: "Sign in to YouTube".into(),
        start: START.into(),
        landing: LANDING.into(),
        proof_cookie: "SAPISID".into(),
        profile,
    };
    match ferristube_account_sys::sign_in(page) {
        Ok(SignIn::Cookies(cookies)) => println!("cookies {cookies}"),
        Ok(SignIn::Cancelled) => println!("cancelled"),
        Err(error) => println!("failed {error:#}"),
    }
}

// Blocks. A profile can hold a signed-in session, and is left behind if the app ends before its window.
pub fn delete_leftover_profile(profile: &Path) {
    let _guard = PROFILE.lock();
    if let Err(error) = forget_profile(profile) {
        log::warn!("{error:#}");
    }
}

// The webview's processes can hold its files for a moment after the window closes. Moving the folder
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
    forget().context("deleting the sign-in window's profile")
}

fn unless_missing(result: io::Result<()>) -> io::Result<()> {
    result.or_else(|error| if error.kind() == ErrorKind::NotFound { Ok(()) } else { Err(error) })
}
