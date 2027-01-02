pub mod text;

use std::fs::File;
use std::io::{Cursor, Read};
use std::path::Path;

use anyhow::{Context, Result, bail, ensure};
use url::Url;
use zip::{CompressionMethod, ZipArchive};

// The record at the end of a zip file, when it has no comment.
const END_SIGNATURE: [u8; 4] = *b"PK\x05\x06";
const END_LENGTH: usize = 22;

pub struct Limits {
    pub size: u64,
    pub files: usize,
}

// At most one byte more than `most`, so that whoever checks it sees that it's too large.
pub fn load(path: &Path, most: u64) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    File::open(path)?.take(most + 1).read_to_end(&mut data)?;
    Ok(data)
}

// Every file in it, by its name. `room` says how large one may be, and nothing for one that doesn't belong there. Reads
// from memory, so that nobody can swap the file between the checks and the use.
pub fn unpack(data: &[u8], limits: &Limits, room: impl Fn(&str) -> Option<usize>) -> Result<Vec<(String, Vec<u8>)>> {
    ensure!(data.len() as u64 <= limits.size, "the file is larger than {} MB", limits.size >> 20);
    let mut archive = ZipArchive::new(Cursor::new(data)).context("this isn't a package, or it's damaged")?;
    ensure!(is_whole(data, &mut archive)?, "the file was put together in a way that hides something");
    ensure!(archive.len() <= limits.files, "it holds more than {} files", limits.files);

    let mut files = Vec::with_capacity(archive.len());
    for index in 0..archive.len() {
        let mut file = archive.by_index(index).context("the file is damaged")?;
        let name = file.name().to_owned();
        let Some(most) = room(&name) else { bail!("it holds a file that doesn't belong there: {name:?}") };
        if name.ends_with('/') {
            continue;
        }
        let is_packed_simply = matches!(file.compression(), CompressionMethod::Stored | CompressionMethod::Deflated);
        ensure!(file.is_file() && !file.encrypted() && is_packed_simply, "it holds something odd: {name:?}");
        let content = read(&mut file, most, &name)?;
        files.push((name, content));
    }
    Ok(files)
}

// Whether the archive is all there is: no bytes before or after it, no name twice, no data that two files share.
fn is_whole(data: &[u8], archive: &mut ZipArchive<Cursor<&[u8]>>) -> Result<bool> {
    let Some(end) = data.len().checked_sub(END_LENGTH).and_then(|start| data.get(start..)) else { return Ok(false) };
    let files = usize::from(u16::from_le_bytes([end[10], end[11]]));
    Ok(end.starts_with(&END_SIGNATURE)
        && files == archive.len()
        && archive.offset() == 0
        && !archive.has_overlapping_files().context("the file is damaged")?)
}

// Counts what comes out, because the size that a file claims to have can be wrong.
fn read(file: &mut impl Read, most: usize, name: &str) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    file.take(most as u64 + 1).read_to_end(&mut data).with_context(|| format!("{name} is damaged"))?;
    ensure!(data.len() <= most, "{name} is larger than {} KB", most >> 10);
    Ok(data)
}

// Without a folder, so it can't lead anywhere.
pub fn is_file_name(name: &str) -> bool {
    let is_allowed = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_');
    (1..=80).contains(&name.len()) && !name.starts_with('.') && name.bytes().all(is_allowed)
}

// Over TLS, on the usual port, and without a name and password in the address.
pub fn is_safe(address: &Url) -> bool {
    address.scheme() == "https"
        && address.port().is_none()
        && address.username().is_empty()
        && address.password().is_none()
}

pub fn is_website(address: &str) -> bool {
    Url::parse(address).is_ok_and(|address| is_safe(&address))
}
