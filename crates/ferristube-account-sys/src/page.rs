use std::path::PathBuf;

// Only Windows lets programs that aren't browsers ask for the passkeys of any site.
pub const WINDOW_TAKES_PASSKEYS: bool = cfg!(windows);

pub struct SignInPage {
    pub title: String,
    pub start: String,
    pub landing: String,
    // Only a signed-in session has it.
    pub proof_cookie: String,
    pub profile: PathBuf,
    pub offer: Option<Offer>,
}

// A strip above the page, whose button ends the window with `SignIn::UseBrowser`.
pub struct Offer {
    pub text: String,
    pub button: String,
}

pub enum SignIn {
    Cookies(String),
    Cancelled,
    // The person would rather use their own browser.
    UseBrowser,
    // The browser was closed before anybody was signed in.
    ClosedEarly,
}
