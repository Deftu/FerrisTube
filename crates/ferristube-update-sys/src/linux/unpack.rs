use std::fs::{File, create_dir_all, read_dir};
use std::io::{BufReader, Error, Read, Result, Seek, SeekFrom, copy};
use std::path::{Component, Path, PathBuf};

use flate2::read::GzDecoder;
use tar::{Archive, EntryType};

use super::place::OWN_FOLDERS;
use crate::copy::marker;

// Everything in the archive is below it.
const TOP: &str = "ferristube";
const FOLDERS: [&str; 3] = ["bin", "lib", "share"];

// What a file of this kind says at its end about its size before packing.
pub fn unpacked_size(file: &mut File) -> Result<u64> {
    let mut size = [0; 4];
    file.seek(SeekFrom::End(-4))?;
    file.read_exact(&mut size)?;
    file.rewind()?;
    Ok(u32::from_le_bytes(size).into())
}

pub fn unpack(file: File, to: &Path) -> Result<()> {
    let mut archive = Archive::new(GzDecoder::new(BufReader::new(file)));
    for entry in archive.entries()? {
        let mut entry = entry?;
        let path = entry.path()?.into_owned();
        let Some(inner) = inner(&path) else { return Err(wrong(&path)) };
        let target = to.join(inner);
        match entry.header().entry_type() {
            EntryType::Directory => create_dir_all(&target)?,
            EntryType::Regular => {
                if let Some(folder) = target.parent() {
                    create_dir_all(folder)?;
                }
                let can_run = entry.header().mode()? & 0o100 != 0;
                write(&mut entry, &target, if can_run { 0o755 } else { 0o644 })?;
            }
            _ => return Err(wrong(&path)),
        }
    }
    // Without it, the new version would never look for updates again.
    if marker(&to.join("bin")).as_deref() == Some("tar") {
        Ok(())
    } else {
        Err(Error::other("it isn't a whole package"))
    }
}

fn wrong(path: &Path) -> Error {
    Error::other(format!("{} doesn't belong into a package", path.display()))
}

// The path below the top folder. Nothing if it leads anywhere else.
fn inner(path: &Path) -> Option<PathBuf> {
    let mut names = path.components().map(|part| match part {
        Component::Normal(name) => name.to_str(),
        _ => None,
    });
    if names.next()?? != TOP {
        return None;
    }
    let inner = names.collect::<Option<PathBuf>>()?;
    let first = inner.components().next();
    first.is_none_or(|first| FOLDERS.iter().any(|folder| first.as_os_str() == *folder)).then_some(inner)
}

pub fn write(from: &mut impl Read, to: &Path, mode: u32) -> Result<()> {
    let mut file = File::create_new(to)?;
    copy(from, &mut file)?;
    #[cfg(unix)]
    {
        use std::fs::Permissions;
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(Permissions::from_mode(mode))?;
    }
    #[cfg(not(unix))]
    let _ = mode;
    // Otherwise a power cut after the move can leave empty files.
    file.sync_all()
}

// What to move, below `folder`: files one by one, as there can be others beside them, and our own folders whole, so that
// libraries of the old version don't stay behind.
pub fn items(folder: &Path) -> Result<Vec<PathBuf>> {
    let mut items = Vec::new();
    add_items(folder, Path::new(""), &mut items)?;
    Ok(items)
}

fn add_items(folder: &Path, inner: &Path, items: &mut Vec<PathBuf>) -> Result<()> {
    for entry in read_dir(folder.join(inner))? {
        let entry = entry?;
        let path = inner.join(entry.file_name());
        if entry.file_type()?.is_dir() && !OWN_FOLDERS.iter().any(|own| path == Path::new(own)) {
            add_items(folder, &path, items)?;
        } else {
            items.push(path);
        }
    }
    Ok(())
}
