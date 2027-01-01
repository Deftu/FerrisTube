mod sheet;

use std::path::Path;

use anyhow::{Context, Result, bail};
use block2::RcBlock;
use ferristube_ios_sys::{Topic, listen, on_main};
use futures::channel::mpsc::unbounded;
use objc2::runtime::Bool;
use objc2_foundation::{NSDictionary, NSString, NSURL};
use objc2_ui_kit::{UIApplication, UIApplicationOpenSettingsURLString};
use url::Url;

pub use self::sheet::share;
use crate::{Browser, Programs, SCHEME, Start};

const REASON: &str = "iOS decides which app opens links";

#[derive(Clone, Copy, Debug)]
pub struct Registry;

// The app says in its `Info.plist` which links it takes. YouTube's own addresses only go to the apps that YouTube names.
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

    pub fn programs(self) -> Programs {
        Programs::default()
    }

    // In the person's own browser. A link to YouTube opens YouTube's app instead, if it's there.
    pub fn open(self, link: &Url, _: Option<&Browser>) -> Result<()> {
        open(link.as_str())
    }

    pub fn start_at_sign_in(self, _: &Path, _: &str) -> Result<()> {
        bail!("apps don't start by themselves on iOS")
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

    // The app's own page there, which has what the person allowed.
    pub fn open_settings(self, _: Option<&Browser>) -> Result<()> {
        // SAFETY: it's a constant of the framework.
        open(&unsafe { UIApplicationOpenSettingsURLString }.to_string())
    }
}

fn open(address: &str) -> Result<()> {
    let address = NSURL::URLWithString(&NSString::from_str(address)).context("iOS doesn't know such an address")?;
    on_main(move |main| {
        let opened = RcBlock::new(|is_open: Bool| {
            if !is_open.as_bool() {
                log::warn!("no app opened the link");
            }
        });
        // SAFETY: there are no options whose types could be wrong.
        unsafe {
            UIApplication::sharedApplication(main).openURL_options_completionHandler(
                &address,
                &NSDictionary::new(),
                Some(&opened),
            );
        }
    });
    Ok(())
}

// Nothing takes turns here.
pub struct Claim;

impl Claim {
    pub fn let_go(self) {}
}

// iOS only runs one of the app.
pub fn claim(_: &Path, link: &str) -> Result<Start> {
    let (sender, receiver) = unbounded();
    if !link.is_empty() {
        let _ = sender.unbounded_send(link.to_owned());
    }
    listen(Topic::Link, move |link| {
        let _ = sender.unbounded_send(meant(link));
    });
    Ok(Start::First(receiver, Claim))
}

// Other apps can only hand a page over inside of the app's own kind of link: "ferristube://open?link=", or the page's
// address with "ferristube" in place of "https".
fn meant(link: String) -> String {
    let Some(own) = Url::parse(&link).ok().filter(|url| url.scheme() == SCHEME) else { return link };
    match own.host_str() {
        Some("pair") | None => link,
        Some("open") => {
            let inside = own.query_pairs().find(|(key, _)| key == "link").map(|(_, inside)| inside.into_owned());
            inside.unwrap_or(link)
        }
        Some(_) => format!("https{}", &own.as_str()[SCHEME.len()..]),
    }
}

pub fn link_argument() -> Option<String> {
    None
}
