use std::collections::BTreeMap;
use std::fs::{File, OpenOptions, create_dir_all, read, rename};
use std::io::{ErrorKind, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use aes_gcm::aead::Aead;
use aes_gcm::{Aes256Gcm, KeyInit, Nonce};
use anyhow::{Context, Result, anyhow};

pub type Key = [u8; 32];
type Secrets = BTreeMap<String, Vec<u8>>;

const NONCE: usize = 12;

// One encrypted file with all secrets. Whoever has it can do nothing without the key.
pub struct Sealed {
    path: PathBuf,
    // Other copies of the app wait for this one meanwhile.
    _turn: File,
}

impl Sealed {
    pub fn open(folder: &Path) -> Result<Self> {
        create_dir_all(folder).with_context(|| format!("creating {}", folder.display()))?;
        let turn = private_file(&folder.join("secrets.lock"))?;
        turn.lock().context("waiting for another FerrisTube")?;
        Ok(Self { path: folder.join("secrets"), _turn: turn })
    }

    pub fn read(&self, key: &Key) -> Result<Secrets> {
        let sealed = match read(&self.path) {
            Ok(sealed) => sealed,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Secrets::new()),
            Err(error) => return Err(error).context("reading the saved keys"),
        };
        // Its key is gone if somebody deleted that. Nobody can ever read the file again then, so it starts over.
        Ok(unseal(&sealed, key).unwrap_or_else(|| {
            log::warn!("the saved keys can't be read any more");
            Secrets::new()
        }))
    }

    pub fn write(&self, key: &Key, secrets: &Secrets) -> Result<()> {
        let mut nonce = [0; NONCE];
        getrandom::fill(&mut nonce).map_err(|error| anyhow!("no random numbers: {error}"))?;
        let plain = serde_json::to_vec(secrets)?;
        let sealed = Aes256Gcm::new(key.into()).encrypt(&Nonce::from(nonce), plain.as_slice());
        let sealed = sealed.ok().context("encrypting the saved keys")?;
        // Ending halfway leaves the last file whole.
        let new = self.path.with_extension("new");
        let mut file = private_file(&new)?;
        file.set_len(0)?;
        file.write_all(&nonce)?;
        file.write_all(&sealed)?;
        file.sync_all()?;
        rename(&new, &self.path).context("saving the keys")
    }
}

fn unseal(sealed: &[u8], key: &Key) -> Option<Secrets> {
    let (nonce, sealed) = sealed.split_first_chunk::<NONCE>()?;
    let plain = Aes256Gcm::new(key.into()).decrypt(&Nonce::from(*nonce), sealed).ok()?;
    serde_json::from_slice(&plain).ok()
}

fn private_file(path: &Path) -> Result<File> {
    let file = OpenOptions::new().write(true).create(true).truncate(false).mode(0o600).open(path);
    file.with_context(|| format!("opening {}", path.display()))
}
