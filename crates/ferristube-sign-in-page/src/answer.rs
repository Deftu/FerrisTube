use std::io::{Write, stdout};

use anyhow::{Result, bail};

use crate::SignIn;

// The last line that the process writes.
pub fn say(result: Result<SignIn>) {
    let answer = match result {
        Ok(SignIn::Cookies(cookies)) => format!("cookies {cookies}"),
        Ok(SignIn::Cancelled) => "cancelled".into(),
        Ok(SignIn::UseBrowser) => "browser".into(),
        Ok(SignIn::ClosedEarly) => "early".into(),
        Ok(SignIn::NoWindow) => "no-window".into(),
        Err(error) => format!("failed {error:#}").replace('\n', " "),
    };
    // Nobody reads it if the app is gone.
    let _ = writeln!(stdout(), "{answer}");
}

// Nothing if the process ended without an answer.
pub fn read(output: &str) -> Result<Option<SignIn>> {
    let answer = output.lines().last().unwrap_or_default();
    Ok(Some(match answer.split_once(' ').unwrap_or((answer, "")) {
        ("cookies", cookies) => SignIn::Cookies(cookies.to_owned()),
        ("cancelled", _) => SignIn::Cancelled,
        ("browser", _) => SignIn::UseBrowser,
        ("early", _) => SignIn::ClosedEarly,
        ("no-window", _) => SignIn::NoWindow,
        ("failed", reason) => bail!("{reason}"),
        _ => return Ok(None),
    }))
}
