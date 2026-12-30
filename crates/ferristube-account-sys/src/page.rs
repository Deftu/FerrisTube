use std::path::PathBuf;

pub struct SignInPage {
    pub title: String,
    pub start: String,
    pub landing: String,
    // Only a signed-in session has it.
    pub proof_cookie: String,
    pub profile: PathBuf,
}

pub enum SignIn {
    Cookies(String),
    Cancelled,
}
