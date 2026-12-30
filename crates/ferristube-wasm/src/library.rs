use std::cmp::Ordering;
use std::fs::{create_dir_all, read_dir, read_to_string, remove_dir_all, remove_file, rename, write};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use semver::Version;
use serde::{Deserialize, Serialize};
use serde_json::{from_str, to_vec_pretty};

use crate::package::{ENDING, Package};
use crate::permissions::Permissions;
use crate::settings::is_id;

// Before the id, because Windows can't make folders with names such as "con".
const PREFIX: &str = "extension-";
const RECORD: &str = "installed.json";
const STORE: &str = "store.json";

// The installed extensions, each in its own folder.
#[derive(Clone)]
pub struct Library {
    folder: PathBuf,
}

pub struct Installed {
    pub package: Package,
    pub is_on: bool,
    // Why FerrisTube switched it off.
    pub trouble: Option<String>,
    folder: PathBuf,
}

// One that can only be removed, or installed again.
#[derive(Debug)]
pub struct Broken {
    pub id: String,
    pub reason: String,
    // The ids of its settings with a key, as far as they're known.
    pub secrets: Vec<String>,
}

// What installing a package would do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    Install,
    // Over one that can't be read, so nobody can say whether it's the same extension. Its store stays.
    Repair,
    // `new` is what it may do from now on, and couldn't before.
    Update { from: Version, new: Permissions, author_was: Option<String> },
    Reinstall { new: Permissions, author_was: Option<String> },
    GoBack { from: Version, new: Permissions, author_was: Option<String> },
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    // The SHA-256 of the package, which is also its file name.
    digest: String,
    // What the person agreed to.
    permissions: Permissions,
    is_on: bool,
    trouble: Option<String>,
    // The settings with a key, to delete the keys by when the package can't be read any more.
    #[serde(default)]
    secrets: Vec<String>,
}

impl Library {
    pub fn new(folder: PathBuf) -> Self {
        Self { folder }
    }

    // Reads and checks every package again.
    pub fn list(&self) -> Result<Vec<Result<Installed, Broken>>> {
        let folders = match read_dir(&self.folder) {
            Ok(folders) => folders,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error).context("looking for extensions"),
        };
        let mut found = Vec::new();
        for folder in folders {
            let name = folder?.file_name();
            let Some(id) = name.to_str().and_then(|name| name.strip_prefix(PREFIX)).filter(|id| is_id(id)) else {
                continue;
            };
            found.push(self.find(id).map_err(|error| Broken {
                id: id.to_owned(),
                reason: format!("{error:#}"),
                secrets: self.secrets_of(id),
            }));
        }
        Ok(found)
    }

    pub fn step(&self, package: &Package) -> Step {
        let id = &package.manifest.id;
        let Ok(old) = self.find(id) else {
            return if self.has_files_of(id) { Step::Repair } else { Step::Install };
        };
        let (old, new) = (old.package.manifest, &package.manifest);
        let from = old.version;
        let author_was = (old.author != new.author).then_some(old.author);
        let permissions = new.permissions.beyond(&old.permissions);
        match new.version.cmp(&from) {
            Ordering::Greater => Step::Update { from, new: permissions, author_was },
            Ordering::Less => Step::GoBack { from, new: permissions, author_was },
            Ordering::Equal => Step::Reinstall { new: permissions, author_was },
        }
    }

    // For after the person has seen the permissions and agreed. An older version keeps its store and its switch.
    // It has to be stopped before.
    pub fn install(&self, package: Package) -> Result<Installed> {
        let folder = self.folder_of(&package.manifest.id)?;
        create_dir_all(&folder)?;
        let is_on = read_record(&folder).is_none_or(|record| record.is_on || record.trouble.is_some());
        let path = package_path(&folder, &package.digest);
        let partial = path.with_extension("partial");
        write(&partial, &package.data)?;
        rename(partial, path).context("saving the extension")?;

        let record = Record {
            digest: package.digest.clone(),
            permissions: package.manifest.permissions.clone(),
            is_on,
            trouble: None,
            secrets: package.manifest.secrets().map(str::to_owned).collect(),
        };
        // From here on the new one counts. Before, the old one is still whole.
        write_record(&folder, &record)?;
        remove_other_packages(&folder, &package.digest);
        Ok(Installed { package, is_on, trouble: None, folder })
    }

    // With the reason, if it's FerrisTube that switches it off.
    pub fn switch(&self, id: &str, is_on: bool, trouble: Option<String>) -> Result<()> {
        let folder = self.folder_of(id)?;
        let record = read_record(&folder).with_context(|| format!("{id} isn't installed"))?;
        write_record(&folder, &Record { is_on, trouble, ..record })
    }

    // With its store. It has to be stopped before.
    pub fn remove(&self, id: &str) -> Result<()> {
        match remove_dir_all(self.folder_of(id)?) {
            Err(error) if error.kind() != ErrorKind::NotFound => Err(error).context("removing the extension"),
            _ => Ok(()),
        }
    }

    // Checks its package again.
    pub fn find(&self, id: &str) -> Result<Installed> {
        let folder = self.folder_of(id)?;
        let record = read_record(&folder).context("its files are damaged")?;
        // It names a file, and could have been changed.
        ensure!(record.digest.bytes().all(|byte| byte.is_ascii_hexdigit()), "its files are damaged");
        let package = Package::open(&package_path(&folder, &record.digest))?;
        let is_same = package.digest == record.digest
            && package.manifest.id == id
            && package.manifest.permissions == record.permissions;
        ensure!(is_same, "its files were changed after it was installed");
        Ok(Installed { package, is_on: record.is_on, trouble: record.trouble, folder })
    }

    // Whether there is one with this id, damaged or not.
    pub fn has_files_of(&self, id: &str) -> bool {
        self.folder_of(id).is_ok_and(|folder| folder.exists())
    }

    // Also of one that is damaged.
    pub fn secrets_of(&self, id: &str) -> Vec<String> {
        self.folder_of(id).ok().and_then(|folder| read_record(&folder)).map(|record| record.secrets).unwrap_or_default()
    }

    fn folder_of(&self, id: &str) -> Result<PathBuf> {
        ensure!(is_id(id), "{id:?} can't be the id of an extension");
        Ok(self.folder.join(format!("{PREFIX}{id}")))
    }
}

impl Installed {
    pub(crate) fn store_path(&self) -> PathBuf {
        self.folder.join(STORE)
    }
}

fn package_path(folder: &Path, digest: &str) -> PathBuf {
    folder.join(digest).with_extension(ENDING)
}

fn read_record(folder: &Path) -> Option<Record> {
    from_str(&read_to_string(folder.join(RECORD)).ok()?).ok()
}

fn write_record(folder: &Path, record: &Record) -> Result<()> {
    let path = folder.join(RECORD);
    let partial = path.with_extension("partial");
    write(&partial, to_vec_pretty(record)?)?;
    rename(partial, path).context("saving what is installed")
}

// What stays behind only takes up space.
fn remove_other_packages(folder: &Path, digest: &str) {
    for file in read_dir(folder).into_iter().flatten().flatten() {
        let path = file.path();
        let is_package = path.extension().is_some_and(|extension| extension == ENDING);
        if is_package && path.file_stem().is_some_and(|stem| stem != digest) {
            let _ = remove_file(path);
        }
    }
}
