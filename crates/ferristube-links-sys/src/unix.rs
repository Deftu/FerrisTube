mod only_one;
mod startup;

use std::path::Path;
use std::process::{Command, Stdio};
use std::thread::spawn;

use anyhow::{Context, Result, bail};
use url::Url;

pub use self::only_one::{Claim, claim, others_run};
use crate::Browser;
#[cfg(target_os = "macos")]
use crate::Programs;
#[cfg(target_os = "linux")]
use crate::linux::{OPENER, start_file};
#[cfg(target_os = "macos")]
use crate::macos::{OPENER, programs, start_file};

const REASON: &str = "links from other programs aren't supported on this platform yet";

#[derive(Clone, Copy, Debug)]
pub struct Registry;

impl Registry {
    // Whether the app can take links from other programs, as a browser does.
    pub const IS_SUPPORTED: bool = false;
    pub const SYSTEM: Self = Self;

    pub const fn below(_: &'static str) -> Self {
        Self
    }

    pub fn register(self, _: &Path) -> Result<()> {
        bail!(REASON)
    }

    pub fn unregister(self) -> Result<()> {
        bail!(REASON)
    }

    pub fn renew(self) -> Result<()> {
        Ok(())
    }

    pub fn is_registered(self, _: &Path) -> bool {
        false
    }

    pub fn is_misplaced(self) -> bool {
        false
    }

    pub fn is_default(self, _: &str) -> bool {
        false
    }

    pub fn default_browser(self) -> Option<Browser> {
        None
    }

    pub fn browsers(self) -> Vec<Browser> {
        Vec::new()
    }

    #[cfg(target_os = "macos")]
    pub fn programs(self) -> Programs {
        programs()
    }

    // In the person's own browser, which can't be this app.
    pub fn open(self, link: &Url, _: Option<&Browser>) -> Result<()> {
        let mut opener = Command::new(OPENER);
        opener.arg(link.as_str()).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        let mut opener = opener.spawn().with_context(|| format!("starting {OPENER}"))?;
        // It has to be waited for, or it stays in the list of programs.
        spawn(move || opener.wait());
        Ok(())
    }

    // Starts the program with this argument whenever the user signs in.
    pub fn start_at_sign_in(self, program: &Path, argument: &str) -> Result<()> {
        startup::add(&start_file()?, program, argument).context("starting at sign-in")
    }

    pub fn allow_start(self) -> Result<()> {
        Ok(())
    }

    // Leaves the entry of another copy of the program alone.
    pub fn stop_starting(self, program: &Path, argument: &str) -> Result<()> {
        startup::remove(&start_file()?, program, argument).context("not starting at sign-in")
    }

    pub fn is_start_blocked(self) -> bool {
        false
    }

    pub fn open_settings(self, _: Option<&Browser>) -> Result<()> {
        bail!(REASON)
    }
}

pub fn link_argument() -> Option<String> {
    None
}
