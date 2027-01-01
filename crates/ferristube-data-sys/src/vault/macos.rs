use std::fs::read_to_string;

use anyhow::{Context, Result};
use directories::ProjectDirs;
use security_framework::os::macos::keychain::SecKeychain;
use security_framework::passwords::delete_generic_password;

pub const SERVICE: &str = "FerrisTube";
// Everything is in a file, whose key is the only entry. This says which number the entry has.
const NUMBER: &str = "secrets.key";
const SECRETS: &str = "secrets";
// An update gives the key the next number, and can leave the old entry behind.
const MOST: u32 = 1000;
const NOT_FOUND: i32 = -25300;

pub fn count(_: &str) -> Result<usize> {
    let project = ProjectDirs::from("dev", "Deftu", "Ferristube").context("no home folder found")?;
    Ok(usize::from(project.data_local_dir().join(SECRETS).exists()))
}

// The file goes with the settings. Without its key, nobody can read it.
pub fn clear(service: &str) -> Result<()> {
    let project = ProjectDirs::from("dev", "Deftu", "Ferristube").context("no home folder found")?;
    let text = read_to_string(project.data_local_dir().join(NUMBER)).unwrap_or_default();
    let last = text.split_once(' ').and_then(|(number, _)| number.parse().ok()).unwrap_or(1_u32);
    // Otherwise macOS could ask for a password once for each of them.
    let _quiet = SecKeychain::disable_user_interaction();
    let mut first = None;
    for number in last.saturating_sub(MOST).max(1)..=last.saturating_add(1) {
        match delete_generic_password(service, &format!("Key {number} for saved sign-ins")) {
            Err(error) if error.code() != NOT_FOUND => drop(first.get_or_insert(error)),
            _ => {}
        }
    }
    first.map_or(Ok(()), |error| Err(error).context("deleting the key in the Keychain"))
}
