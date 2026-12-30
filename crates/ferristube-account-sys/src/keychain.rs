use std::env::current_exe;
use std::fs::{read_to_string, write};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use anyhow::{Context, Result, anyhow, bail};
use directories::ProjectDirs;
use keyring::Entry;
use parking_lot::Mutex;
use security_framework::os::macos::keychain::SecKeychain;
use security_framework::passwords::delete_generic_password;

use crate::sealed::{Key, Sealed};

const SERVICE: &str = "FerrisTube";

// macOS asks the person each time that a version without a developer's signature reads what an older one saved. So the
// Keychain has only one entry, which opens the file with everything else. It's read once, and after an update this
// version saves it again as its own.
static KEY: Mutex<Known> = Mutex::new(Known::NotAsked);

enum Known {
    NotAsked,
    Key(Key),
    // Asking again right after a no would look like a loop.
    Refused(String),
}

pub fn load(name: &str) -> Result<Option<Vec<u8>>> {
    let folder = folder()?;
    let sealed = Sealed::open(&folder)?;
    let Some(key) = saved_key(&folder)? else { return Ok(None) };
    Ok(sealed.read(&key)?.remove(name))
}

pub fn save(name: &str, secret: &[u8]) -> Result<()> {
    let folder = folder()?;
    let sealed = Sealed::open(&folder)?;
    let key = saved_key(&folder)?.map_or_else(|| new_key(&folder), Ok)?;
    let mut secrets = sealed.read(&key)?;
    secrets.insert(name.to_owned(), secret.to_owned());
    sealed.write(&key, &secrets)
}

pub fn delete(name: &str) -> Result<()> {
    delete_where(|saved| saved == name)
}

// Every secret whose name starts with this, for names that nobody knows any more.
pub fn delete_all(prefix: &str) -> Result<()> {
    delete_where(|saved| saved.starts_with(prefix))
}

fn delete_where(is_unwanted: impl Fn(&str) -> bool) -> Result<()> {
    let folder = folder()?;
    let sealed = Sealed::open(&folder)?;
    let Some(key) = saved_key(&folder)? else { return Ok(()) };
    let mut secrets = sealed.read(&key)?;
    let before = secrets.len();
    secrets.retain(|name, _| !is_unwanted(name));
    if secrets.len() == before { Ok(()) } else { sealed.write(&key, &secrets) }
}

// Only while the file is open, so that no other copy of the app does the same.
fn saved_key(folder: &Path) -> Result<Option<Key>> {
    let mut known = KEY.lock();
    match &*known {
        Known::Key(key) => return Ok(Some(*key)),
        Known::Refused(reason) => bail!("{reason}"),
        Known::NotAsked => {}
    }
    let Some(place) = Place::read(folder)? else { return Ok(None) };
    let saved = place.entry()?.get_secret();
    if let Err(keyring::Error::NoEntry) = saved {
        return Ok(None);
    }
    let saved = saved.map_err(|error| {
        let reason = format!("the Keychain keeps the key: {error}");
        *known = Known::Refused(reason.clone());
        anyhow!(reason)
    })?;
    let key = Key::try_from(saved).ok().context("the key in the Keychain is damaged")?;
    *known = Known::Key(key);
    if place.build != this_build()
        && let Err(error) = place.move_on(folder, &key)
    {
        log::warn!("macOS will ask for the key again: {error:#}");
    }
    Ok(Some(key))
}

fn new_key(folder: &Path) -> Result<Key> {
    let mut key = Key::default();
    getrandom::fill(&mut key).map_err(|error| anyhow!("no random numbers: {error}"))?;
    let last = Place::read(folder)?.map_or(0, |place| place.number);
    Place::after(last).save(folder, &key)?;
    *KEY.lock() = Known::Key(key);
    Ok(key)
}

// Which entry of the Keychain has the key, and which build of the app made it.
struct Place {
    number: u32,
    build: String,
}

impl Place {
    fn after(number: u32) -> Self {
        Self { number: number.wrapping_add(1), build: this_build() }
    }

    fn file(folder: &Path) -> PathBuf {
        folder.join("secrets.key")
    }

    fn read(folder: &Path) -> Result<Option<Self>> {
        let text = match read_to_string(Self::file(folder)) {
            Ok(text) => text,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error).context("reading where the key is"),
        };
        let place = text
            .split_once(' ')
            .and_then(|(number, build)| Some(Self { number: number.parse().ok()?, build: build.to_owned() }));
        Ok(place)
    }

    fn user(&self) -> String {
        format!("Key {} for saved sign-ins", self.number)
    }

    fn entry(&self) -> Result<Entry> {
        Ok(Entry::new(SERVICE, &self.user())?)
    }

    fn save(&self, folder: &Path, key: &Key) -> Result<()> {
        // Left over if the app ended halfway once, and only then is there one.
        self.forget();
        self.entry()?.set_secret(key).context("saving a key in the Keychain")?;
        write(Self::file(folder), format!("{} {}", self.number, self.build)).context("saving where the key is")
    }

    fn move_on(&self, folder: &Path, key: &Key) -> Result<()> {
        Self::after(self.number).save(folder, key)?;
        self.forget();
        Ok(())
    }

    // Rather leaves it there than ask the person.
    fn forget(&self) {
        let _quiet = SecKeychain::disable_user_interaction();
        let _ = delete_generic_password(SERVICE, &self.user());
    }
}

// macOS tells versions without a signature apart by what's in the program.
fn this_build() -> String {
    let file = current_exe().and_then(|program| program.metadata());
    let Ok(file) = file else { return String::new() };
    let changed = file.modified().ok().and_then(|at| at.duration_since(UNIX_EPOCH).ok()).unwrap_or_default();
    format!("{} {}", file.len(), changed.as_secs())
}

fn folder() -> Result<PathBuf> {
    let project = ProjectDirs::from("dev", "Deftu", "Ferristube").context("no home folder found")?;
    Ok(project.data_local_dir().to_owned())
}
