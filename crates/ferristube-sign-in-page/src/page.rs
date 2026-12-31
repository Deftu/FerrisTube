use std::path::PathBuf;

const START: &str =
    "https://accounts.google.com/ServiceLogin?service=youtube&continue=https%3A%2F%2Fwww.youtube.com%2F";
const LANDING: &str = "https://www.youtube.com/";

// For a phone, above the page. The systems only give an app the passkeys of sites that name it, and Google's don't name
// this one.
pub const NO_PASSKEYS: &str = "Passkeys don't work here. Tap \"Try another way\".";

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
#[derive(Clone, Debug)]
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
    // This computer lacks what the window needs.
    NoWindow,
}

impl SignInPage {
    pub fn google(profile: PathBuf, offer: Option<Offer>) -> Self {
        Self {
            title: "Sign in to YouTube".into(),
            start: START.into(),
            landing: LANDING.into(),
            proof_cookie: "SAPISID".into(),
            profile,
            offer,
        }
    }
}
