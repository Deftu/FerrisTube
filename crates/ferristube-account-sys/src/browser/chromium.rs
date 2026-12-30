use std::fs::{copy, create_dir_all, write};
use std::path::Path;

use anyhow::{Context, Result};
use ferristube_links_sys::Program;
use ferristube_sign_in_page::is_sent_to;
use rusqlite::{Connection, OpenFlags};
use serde::Deserialize;
use serde_json::from_value;
use url::Url;

use super::process::command;
use super::{devtools, text};

// All but the last stop Google from binding the session to a key that only this browser holds: a bound session stops
// working for the app after a few hours. The last one keeps Edge from signing in to the person's Microsoft account.
const SWITCHED_OFF: &str = "--disable-features=DeviceBoundSessions,EnableBoundSessionCredentials,\
                            EnableChromeRefreshTokenBinding,EnableOAuthMultiloginCookiesBinding,\
                            EnableOAuthMultiloginStandardCookiesBinding,msImplicitSignin";
const PREFERENCES: &str = r#"{"signin":{"allowed":false,"bound_session_credentials_enabled":false}}"#;
// Opera keeps everything in the folder itself.
const HISTORIES: [&str; 2] = ["Default/History", "History"];

#[derive(Deserialize)]
struct Answer {
    cookies: Vec<Cookie>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Cookie {
    name: String,
    value: String,
    domain: String,
    path: String,
    // Those with one only count inside of other sites.
    partition_key: Option<serde_json::Value>,
}

pub fn prepare(profile: &Path, start: &str) -> Result<Vec<String>> {
    let folder = profile.join("Default");
    create_dir_all(&folder).context("preparing the browser")?;
    write(folder.join("Preferences"), PREFERENCES).context("preparing the browser")?;
    let mut arguments = common(profile)?;
    arguments.push(start.to_owned());
    Ok(arguments)
}

fn common(profile: &Path) -> Result<Vec<String>> {
    let own = [
        "--no-first-run",
        "--no-default-browser-check",
        "--allow-browser-signin=false",
        "--disable-sync",
        SWITCHED_OFF,
        // The key for the cookies would otherwise be in the person's keychain, which can ask for a password.
        #[cfg(target_os = "macos")]
        "--use-mock-keychain",
        #[cfg(target_os = "linux")]
        "--password-store=basic",
    ];
    let mut arguments = vec![format!("--user-data-dir={}", text(profile)?)];
    arguments.extend(own.map(str::to_owned));
    Ok(arguments)
}

// Windows lets nobody read the cookies while the browser runs, but the history. Google only leads to the page once
// somebody is signed in.
pub fn has_visited(profile: &Path, page: &Url) -> bool {
    HISTORIES.iter().any(|history| {
        // The file is locked while the browser writes, and a half-written copy fails here. The next look finds it.
        let seen = profile.join("history-seen");
        copy(profile.join(history), &seen).is_ok() && is_in_history(&seen, page).unwrap_or(false)
    })
}

fn is_in_history(file: &Path, page: &Url) -> rusqlite::Result<bool> {
    let file = Connection::open_with_flags(file, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    let mut found = file.prepare("SELECT 1 FROM urls WHERE substr(url, 1, length(?1)) = ?1 LIMIT 1")?;
    found.exists([page.as_str()])
}

// They're encrypted, so the browser itself has to read them. Nobody is signing in any more, so it can be asked now.
pub fn cookies(program: &Program, profile: &Path, page: &Url) -> Result<Vec<(String, String)>> {
    let mut arguments = common(profile)?;
    let hidden = ["--headless=new", "--disable-background-networking", "--disable-component-update"];
    arguments.extend(hidden.map(str::to_owned));
    let answer = devtools::ask(command(program, profile)?, arguments, "about:blank", "Storage.getCookies")?;
    // An error of the parser could repeat a part of the text.
    let Ok(Answer { cookies }) = from_value(answer) else { anyhow::bail!("the browser's cookies can't be read") };
    let sent = cookies.into_iter().filter(|cookie| cookie.partition_key.is_none());
    let sent = sent.filter(|cookie| is_sent_to(page, &cookie.domain, &cookie.path));
    Ok(sent.map(|cookie| (cookie.name, cookie.value)).collect())
}
