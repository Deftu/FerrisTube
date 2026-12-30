use std::fs::write;
use std::path::Path;

use anyhow::{Context, Result};
use ferristube_sign_in_page::is_sent_to;
use rusqlite::{Connection, OpenFlags};
use url::Url;

use super::text;

// Without welcome pages and questions, also those that Zen and Floorp add. LibreWolf would delete the cookies as it
// closes, before anybody has read them. The third from last lets others read them while it runs.
const PREFERENCES: &str = r#"user_pref("browser.aboutwelcome.enabled", false);
user_pref("browser.preonboarding.enabled", false);
user_pref("termsofuse.bypassNotification", true);
user_pref("datareporting.policy.dataSubmissionEnabled", false);
user_pref("toolkit.telemetry.reportingpolicy.firstRun", false);
user_pref("browser.startup.homepage_override.mstone", "ignore");
user_pref("startup.homepage_welcome_url", "");
user_pref("browser.shell.checkDefaultBrowser", false);
user_pref("app.normandy.enabled", false);
user_pref("zen.welcome-screen.seen", true);
user_pref("floorp.browser.welcome.page.shown", true);
user_pref("floorp.releaseNotes.mode", "disabled");
user_pref("floorp.releaseNotes.choiceConfirmed", true);
user_pref("privacy.sanitize.sanitizeOnShutdown", false);
user_pref("storage.sqlite.exclusiveLock.enabled", false);
user_pref("signon.rememberSignons", false);
user_pref("browser.sessionstore.resume_from_crash", false);
"#;

pub fn prepare(profile: &Path, start: &str) -> Result<Vec<String>> {
    write(profile.join("user.js"), PREFERENCES).context("preparing Firefox")?;
    // On Windows, it starts itself again. The program we know has to stay until that one ends.
    let wait = cfg!(windows).then(|| "--wait-for-browser".to_owned());
    let own = ["-no-remote", "-profile", text(profile)?, start].map(str::to_owned);
    Ok(wait.into_iter().chain(own).collect())
}

pub fn has_cookie(profile: &Path, page: &Url, name: &str) -> bool {
    // There is no file at first, and it can be busy.
    cookies(profile, page).is_ok_and(|cookies| cookies.iter().any(|(found, _)| found == name))
}

pub fn cookies(profile: &Path, page: &Url) -> Result<Vec<(String, String)>> {
    let file = profile.join("cookies.sqlite");
    if !file.exists() {
        return Ok(Vec::new());
    }
    let flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let read = || {
        let file = Connection::open_with_flags(&file, flags)?;
        // Those with attributes only count inside of other sites.
        let mut rows = file.prepare("SELECT name, value, host, path FROM moz_cookies WHERE originAttributes = ''")?;
        let rows = rows.query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)))?;
        rows.collect::<rusqlite::Result<Vec<(String, String, String, String)>>>()
    };
    let all = read().context("reading Firefox's cookies")?;
    let sent = all.into_iter().filter(|(_, _, host, path)| is_sent_to(page, host, path));
    Ok(sent.map(|(name, value, ..)| (name, value)).collect())
}
