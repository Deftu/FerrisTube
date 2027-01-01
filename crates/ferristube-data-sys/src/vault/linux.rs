use std::collections::HashMap;

use anyhow::{Context, Result};
use dbus_secret_service::{EncryptionType, Error, SearchItemsResult, SecretService};

pub const SERVICE: &str = "ferristube";

pub fn count(service: &str) -> Result<usize> {
    let Some(store) = connect()? else { return Ok(0) };
    let SearchItemsResult { unlocked, locked } = search(&store, service)?;
    Ok(unlocked.len() + locked.len())
}

// The desktop asks for the password of a locked keyring.
pub fn clear(service: &str) -> Result<()> {
    let Some(store) = connect()? else { return Ok(()) };
    let SearchItemsResult { unlocked, locked } = search(&store, service)?;
    if !locked.is_empty() {
        store.unlock_all(&locked.iter().collect::<Vec<_>>()).context("unlocking the keyring")?;
    }
    let mut first = None;
    for item in unlocked.iter().chain(&locked) {
        match item.delete() {
            Ok(()) | Err(Error::NoResult) => {}
            Err(error) => drop(first.get_or_insert(error)),
        }
    }
    first.map_or(Ok(()), |error| Err(error).context("deleting a saved key"))
}

// Nothing if there is no keyring, as nothing can have been saved then. No secret goes over the line.
fn connect() -> Result<Option<SecretService>> {
    match SecretService::connect(EncryptionType::Plain) {
        Ok(store) => Ok(Some(store)),
        Err(Error::Unavailable) => Ok(None),
        Err(error) => Err(error).context("reaching the keyring"),
    }
}

fn search<'a>(store: &'a SecretService, service: &str) -> Result<SearchItemsResult<dbus_secret_service::Item<'a>>> {
    store.search_items(HashMap::from([("service", service)])).context("looking for saved keys")
}
