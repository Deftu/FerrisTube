use std::net::SocketAddr;

use anyhow::{Context, Result, bail};
use iroh::{EndpointId, SecretKey};
use serde::{Deserialize, Serialize};

use crate::message::Abilities;
use crate::places::Places;
use crate::wire::unix_seconds;

const KEY: &str = "device link key";
const DEVICES: &str = "device link devices";
const FORMAT: u32 = 1;

// Where the key and the paired devices are kept. It has to be a place that other people can't read or change:
// whoever is on the list may control this device. Called on a thread that may block.
pub trait Store: Send + Sync + 'static {
    fn load(&self, name: &str) -> Result<Option<Vec<u8>>>;
    fn save(&self, name: &str, secret: &[u8]) -> Result<()>;
    fn delete(&self, name: &str) -> Result<()>;
}

#[cfg(feature = "system-store")]
pub struct SystemStore;

#[cfg(feature = "system-store")]
impl Store for SystemStore {
    fn load(&self, name: &str) -> Result<Option<Vec<u8>>> {
        ferristube_account_sys::load(name)
    }

    fn save(&self, name: &str, secret: &[u8]) -> Result<()> {
        ferristube_account_sys::save(name, secret)
    }

    fn delete(&self, name: &str) -> Result<()> {
        ferristube_account_sys::delete(name)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SavedDevice {
    pub id: EndpointId,
    pub name: String,
    // Where it was when it was paired. `Places` knows where it has been since.
    pub addresses: Vec<SocketAddr>,
    // Nothing if it wasn't connected yet, or has an older version.
    #[serde(default)]
    pub abilities: Option<Abilities>,
    // Only the two devices know it. See `finding`.
    pub finding: [u8; 32],
    // In seconds since 1970, to the day.
    #[serde(default)]
    pub seen: u64,
    // How many milliseconds its clock is ahead of this one's, if that's a lot.
    #[serde(default)]
    pub clock: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SavedDevices {
    format: u32,
    // Asked for again on the next start, so that the others find this device where it was.
    pub port: u16,
    pub devices: Vec<SavedDevice>,
    // Those that may not know yet that they were removed here. They're let in to be told, the newest first.
    #[serde(default)]
    pub removed: Vec<Removed>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Removed {
    pub id: EndpointId,
    pub finding: [u8; 32],
    #[serde(default)]
    pub at: u64,
}

impl Removed {
    pub fn now(id: EndpointId, finding: [u8; 32]) -> Self {
        Self { id, finding, at: unix_seconds() }
    }
}

impl SavedDevices {
    pub fn new(port: u16, devices: Vec<SavedDevice>, removed: Vec<Removed>) -> Self {
        Self { format: FORMAT, port, devices, removed }
    }
}

pub fn load_devices(store: &dyn Store) -> Result<SavedDevices> {
    let Some(saved) = store.load(DEVICES)? else { return Ok(SavedDevices::new(0, Vec::new(), Vec::new())) };
    let saved: SavedDevices = serde_json::from_slice(&saved).context("the list of paired devices is damaged")?;
    if saved.format != FORMAT {
        bail!("the list of paired devices is from another version");
    }
    Ok(saved)
}

pub fn save_devices(store: &dyn Store, devices: &SavedDevices) -> Result<()> {
    store.save(DEVICES, &serde_json::to_vec(devices)?)
}

// Made the first time a device is paired.
pub fn key(store: &dyn Store) -> Result<SecretKey> {
    if let Some(key) = store.load(KEY)? {
        let key: [u8; 32] = key.as_slice().try_into().context("the key of this device is damaged")?;
        return Ok(SecretKey::from_bytes(&key));
    }
    let key = SecretKey::generate();
    store.save(KEY, &key.to_bytes())?;
    Ok(key)
}

// Gives this device a new identity, so all others have to be paired again.
pub fn forget(store: &dyn Store) -> Result<()> {
    Places::delete(store)?;
    store.delete(DEVICES)?;
    store.delete(KEY)
}
