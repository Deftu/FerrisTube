use std::sync::Arc;

use anyhow::{Context, Result};
use parking_lot::{Mutex, RwLock};
use serde::{Deserialize, Serialize};
use tokio::task::spawn_blocking;

use crate::pref::{self, Choices};
use crate::session::{expiry, now, shared_cookies};

const SECRET: &str = "youtube guest";
// YouTube renews the same cookies with every page. Saving each time would only move their end by seconds.
const RENEWAL: i64 = 24 * 60 * 60;

// Who YouTube takes the app for while nobody is signed in.
#[derive(Default)]
pub struct Guest {
    cookies: RwLock<Vec<GuestCookie>>,
    // What the credential store holds. Without it the guest lasts as long as the app runs.
    saved: Option<Mutex<Vec<GuestCookie>>>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
struct GuestCookie {
    name: String,
    value: String,
    // In Unix seconds. Without one it ends with the app, as a browser's session cookies do.
    expires: Option<i64>,
}

impl GuestCookie {
    fn is_live(&self, now: i64) -> bool {
        self.expires.is_none_or(|at| at > now)
    }
}

impl Guest {
    pub fn load() -> Self {
        let mut cookies = stored().unwrap_or_else(|error| {
            log::warn!("couldn't read the saved guest: {error:#}");
            Vec::new()
        });
        let saved = Some(Mutex::new(cookies.clone()));
        let now = now();
        cookies.retain(|cookie| cookie.is_live(now));
        Self { cookies: RwLock::new(cookies), saved }
    }

    pub fn cookie_header(&self, choices: &Choices) -> Option<String> {
        let now = now();
        let cookies = self.cookies.read();
        let live = cookies.iter().filter(|cookie| cookie.is_live(now));
        let header = pref::header(live.map(|cookie| (&*cookie.name, &*cookie.value)), choices);
        (!header.is_empty()).then_some(header)
    }

    pub fn adopt<'a>(self: &Arc<Self>, set_cookies: impl IntoIterator<Item = &'a str>, choices: &Choices) {
        if self.merge(set_cookies, choices) && self.saved.is_some() {
            let guest = self.clone();
            spawn_blocking(move || {
                if let Err(error) = guest.save() {
                    log::warn!("couldn't save the guest: {error:#}");
                }
            });
        }
    }

    fn merge<'a>(&self, set_cookies: impl IntoIterator<Item = &'a str>, choices: &Choices) -> bool {
        let now = now();
        let mut changed = false;
        let mut cookies = self.cookies.write();
        for line in shared_cookies(set_cookies) {
            let old = cookies.iter().position(|cookie| cookie.name == line.name());
            let new = GuestCookie {
                name: line.name().to_owned(),
                value: pref::received(line.name(), old.map(|at| &*cookies[at].value), line.value(), choices),
                expires: expiry(&line, now),
            };
            match old {
                Some(at) if !new.is_live(now) => {
                    cookies.remove(at);
                }
                Some(at) if is_renewed(&cookies[at], &new) => cookies[at] = new,
                None if new.is_live(now) => cookies.push(new),
                _ => continue,
            }
            changed = true;
        }
        changed
    }

    fn save(&self) -> Result<()> {
        let Some(saved) = &self.saved else { return Ok(()) };
        let mut saved = saved.lock();
        let lasting: Vec<_> = self.cookies.read().iter().filter(|cookie| cookie.expires.is_some()).cloned().collect();
        if *saved != lasting {
            ferristube_account_sys::save(SECRET, &serde_json::to_vec(&lasting)?)?;
            *saved = lasting;
        }
        Ok(())
    }
}

fn is_renewed(old: &GuestCookie, new: &GuestCookie) -> bool {
    old.value != new.value
        || match (old.expires, new.expires) {
            (Some(old), Some(new)) => old.abs_diff(new) >= RENEWAL.unsigned_abs(),
            (old, new) => old != new,
        }
}

fn stored() -> Result<Vec<GuestCookie>> {
    let Some(secret) = ferristube_account_sys::load(SECRET)? else { return Ok(Vec::new()) };
    // The parser's own error can quote a cookie.
    serde_json::from_slice(&secret).ok().context("it is damaged")
}
