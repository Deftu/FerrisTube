use std::path::Path;

use anyhow::{Result, bail};
use ferristube_android_sys::Argument::Text;
use ferristube_android_sys::{Topic, call_static, listen};
use futures::channel::mpsc::unbounded;
use url::Url;

use crate::{Browser, Programs, Start};

const REASON: &str = "Android's settings decide which app opens links";

#[derive(Clone, Copy, Debug)]
pub struct Registry;

// The app says in its manifest which links and files it takes. The person chooses the rest in Android's settings.
impl Registry {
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

    pub fn is_registered(self, _: &Path) -> bool {
        true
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

    // Android's browsers can't be started on a folder of the app's own.
    pub fn programs(self) -> Programs {
        Programs::default()
    }

    // In the person's own browser, also for links that this app takes.
    pub fn open(self, link: &Url, _: Option<&Browser>) -> Result<()> {
        call_static("Links", "open", &[Text(link.as_str())])
    }

    pub fn start_at_sign_in(self, _: &Path, _: &str) -> Result<()> {
        bail!("apps don't start by themselves on Android")
    }

    pub fn allow_start(self) -> Result<()> {
        Ok(())
    }

    pub fn stop_starting(self, _: &Path, _: &str) -> Result<()> {
        Ok(())
    }

    pub fn is_start_blocked(self) -> bool {
        false
    }

    // Where the person can let the app open links.
    pub fn open_settings(self, _: Option<&Browser>) -> Result<()> {
        call_static("Phone", "openLinkSettings", &[])
    }
}

// Nothing takes turns here.
pub struct Claim;

impl Claim {
    pub fn let_go(self) {}
}

// Android only runs one of the app. What comes are links and the paths of files, which are copies of the app's own.
pub fn claim(_: &Path, link: &str) -> Result<Start> {
    let (sender, receiver) = unbounded();
    if !link.is_empty() {
        let _ = sender.unbounded_send(link.to_owned());
    }
    listen(Topic::Link, move |event| {
        let _ = sender.unbounded_send(event.text);
    });
    Ok(Start::First(receiver, Claim))
}

pub fn link_argument() -> Option<String> {
    None
}
