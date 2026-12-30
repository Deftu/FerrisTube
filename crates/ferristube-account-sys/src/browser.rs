mod chromium;
mod devtools;
mod firefox;
#[cfg(windows)]
#[path = "browser/windows.rs"]
mod process;
#[cfg(target_os = "macos")]
#[path = "browser/macos.rs"]
mod process;
#[cfg(target_os = "linux")]
#[path = "browser/linux.rs"]
mod process;

use std::fs::create_dir_all;
use std::path::Path;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::thread::sleep;
use std::time::Duration;

use anyhow::{Context, Result};
use ferristube_links_sys::{Engine, Program};
use ferristube_sign_in_page::{SignIn, SignInPage};
use url::Url;

use self::process::Running;

const LOOK_EVERY: Duration = Duration::from_secs(1);
// The last cookies come a moment after the page.
const SETTLING: Duration = Duration::from_secs(2);
// Chromium only writes its cookies every 30 seconds, unless it's closed properly.
const LAST_WRITES: Duration = Duration::from_secs(35);

pub enum Order {
    // The person says that they're signed in.
    Finish,
    Cancel,
}

// Runs the person's own browser on the profile's folder, which has to be new, and waits. It's never controlled while
// the person signs in: Google refuses that, and so passkeys and security keys work as they always do there.
//
// The browser belongs to this process from then on, so it needs one of its own.
pub fn sign_in_with(program: &Program, page: &SignInPage, orders: &Receiver<Order>) -> Result<SignIn> {
    let landing = Url::parse(&page.landing)?;
    create_dir_all(&page.profile).context("making a folder for the browser")?;
    let arguments = match program.engine {
        Engine::Firefox => firefox::prepare(&page.profile, &page.start),
        Engine::Chromium => chromium::prepare(&page.profile, &page.start),
    }?;
    let mut browser = Running::start(&program.path, &arguments, &page.profile)?;
    loop {
        match orders.recv_timeout(LOOK_EVERY) {
            Ok(Order::Cancel) | Err(RecvTimeoutError::Disconnected) => return Ok(SignIn::Cancelled),
            Ok(Order::Finish) => break,
            Err(RecvTimeoutError::Timeout) => {}
        }
        if !browser.is_open() {
            break;
        }
        let is_done = match program.engine {
            Engine::Firefox => firefox::has_cookie(&page.profile, &landing, &page.proof_cookie),
            Engine::Chromium => chromium::has_visited(&page.profile, &landing),
        };
        if is_done {
            sleep(SETTLING);
            break;
        }
    }
    // Two of them would renew the same session, which Google takes for a theft.
    browser.close(LAST_WRITES);
    let cookies = match program.engine {
        Engine::Firefox => firefox::cookies(&page.profile, &landing),
        Engine::Chromium => chromium::cookies(&program.path, &page.profile, &landing),
    }?;
    if !cookies.iter().any(|(name, _)| *name == page.proof_cookie) {
        return Ok(SignIn::ClosedEarly);
    }
    let pairs: Vec<_> = cookies.iter().map(|(name, value)| format!("{name}={value}")).collect();
    Ok(SignIn::Cookies(pairs.join("; ")))
}

fn text(path: &Path) -> Result<&str> {
    path.to_str().context("the folder's path isn't text")
}
