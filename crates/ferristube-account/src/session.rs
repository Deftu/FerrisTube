// Adapted from Aeri (GPL-3.0-only). See THIRD-PARTY.md.

use std::fmt;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Result, ensure};
use cookie::{Cookie, Expiration};
use serde::{Deserialize, Serialize};
use sha1::{Digest, Sha1};

use crate::pref::{self, Choices};

const HASHES: [(&str, &str); 3] =
    [("SAPISIDHASH", "SAPISID"), ("SAPISID1PHASH", "__Secure-1PAPISID"), ("SAPISID3PHASH", "__Secure-3PAPISID")];

// A later sign-in has a bigger one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct SessionId(u64);

impl fmt::Display for SessionId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Session {
    #[serde(default)]
    pub id: SessionId,
    cookies: Vec<(String, String)>,
}

impl Session {
    pub fn new(header: &str) -> Self {
        let cookies = header
            .split(';')
            .filter_map(|pair| pair.trim().split_once('='))
            .map(|(name, value)| (name.to_owned(), value.to_owned()))
            .collect();
        // The time is unique enough: signing in takes a person several seconds.
        let id = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |now| now.as_nanos() as u64);
        Self { id: SessionId(id), cookies }
    }

    // Without cookies there is only the memory of who it was.
    pub fn is_ended(&self) -> bool {
        self.cookies.is_empty()
    }

    pub fn end(&mut self) {
        self.cookies.clear();
    }

    pub fn cookie_header(&self, choices: &Choices) -> String {
        pref::header(self.cookies.iter().map(|(name, value)| (&**name, &**value)), choices)
    }

    pub fn authorization(&self, origin: &str) -> Result<String> {
        let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
        let hashes: Vec<_> = HASHES
            .iter()
            .filter_map(|(scheme, name)| {
                let (_, secret) = self.cookies.iter().find(|(cookie, _)| cookie == name)?;
                Some(format!("{scheme} {now}_{:x}", Sha1::digest(format!("{now} {secret} {origin}"))))
            })
            .collect();
        ensure!(!hashes.is_empty(), "the saved sign-in is incomplete");
        Ok(hashes.join(" "))
    }

    // Google replaces cookies as a session is used, and takes a session that never adopts them
    // for a stolen copy. Deletions are ignored: a revoked session shows up as signed out instead.
    pub fn adopt<'a>(&mut self, set_cookies: impl IntoIterator<Item = &'a str>, choices: &Choices) -> bool {
        let now = now();
        let mut changed = false;
        for cookie in shared_cookies(set_cookies) {
            if cookie.value().is_empty() || expiry(&cookie, now).is_some_and(|at| at <= now) {
                continue;
            }
            let old = self.cookies.iter_mut().find(|(name, _)| name == cookie.name()).map(|(_, value)| value);
            let new = pref::received(cookie.name(), old.as_ref().map(|old| &***old), cookie.value(), choices);
            match old {
                Some(value) if *value == new => {}
                _ if new.is_empty() => {}
                Some(value) => {
                    *value = new;
                    changed = true;
                }
                None => {
                    self.cookies.push((cookie.name().to_owned(), new));
                    changed = true;
                }
            }
        }
        changed
    }
}

pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |now| now.as_secs() as i64)
}

// The ones that every youtube.com address gets.
pub fn shared_cookies<'a>(lines: impl IntoIterator<Item = &'a str>) -> impl Iterator<Item = Cookie<'a>> {
    lines
        .into_iter()
        .filter_map(|line| Cookie::parse(line).ok())
        .filter(|cookie| cookie.domain().is_some_and(|domain| domain.eq_ignore_ascii_case("youtube.com")))
}

// In Unix seconds. `Max-Age` wins over `Expires`.
pub fn expiry(cookie: &Cookie, now: i64) -> Option<i64> {
    match (cookie.max_age(), cookie.expires()) {
        (Some(age), _) => Some(now.saturating_add(age.whole_seconds())),
        (None, Some(Expiration::DateTime(at))) => Some(at.unix_timestamp()),
        _ => None,
    }
}
