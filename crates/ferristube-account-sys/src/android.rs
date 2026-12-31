use std::sync::mpsc::Receiver;

use anyhow::{Result, bail};
use ferristube_android_sys::Argument::{Bytes, Text};
use ferristube_android_sys::{call_static, call_static_bytes, call_static_text};
use ferristube_links_sys::Program;
use ferristube_sign_in_page::{LANDING_HOSTS, NO_PASSKEYS, SignIn, SignInPage};

const VAULT: &str = "Vault";

// Nothing if it was saved on another phone, whose key it needs.
pub fn load(name: &str) -> Result<Option<Vec<u8>>> {
    call_static_bytes(VAULT, "load", &[Text(name)])
}

pub fn save(name: &str, secret: &[u8]) -> Result<()> {
    call_static(VAULT, "save", &[Text(name), Bytes(secret)])
}

pub fn delete(name: &str) -> Result<()> {
    call_static(VAULT, "delete", &[Text(name)])
}

// For names that nobody knows any more.
pub fn delete_all(prefix: &str) -> Result<()> {
    call_static(VAULT, "deleteAll", &[Text(prefix)])
}

// Shows the page above the app and waits for the person, so it must not run on the main thread. The profile isn't used:
// Android has one for the whole app, which is emptied before and after.
pub fn sign_in(page: SignInPage) -> Result<SignIn> {
    let SignInPage { title, start, landing, proof_cookie, .. } = page;
    let hosts = LANDING_HOSTS.join(" ");
    let arguments = [Text(&title), Text(&start), Text(&landing), Text(&hosts), Text(&proof_cookie), Text(NO_PASSKEYS)];
    let cookies = call_static_text("SignInActivity", "signIn", &arguments)?;
    Ok(cookies.map_or(SignIn::Cancelled, SignIn::Cookies))
}

pub enum Order {
    Finish,
    Cancel,
}

pub fn sign_in_with(_: &Program, _: &SignInPage, _: &Receiver<Order>) -> Result<SignIn> {
    bail!("browsers can't be started on a folder of the app's own on Android")
}
