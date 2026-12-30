use std::fs::File;
use std::io::{Cursor, Read};
use std::path::Path;
use std::sync::Arc;

use anyhow::{Context, Result, bail, ensure};
use image::{ImageFormat, ImageReader};
use sha2::{Digest, Sha256};
use zip::{CompressionMethod, ZipArchive};

use crate::limits::{CODE, ICON, ICON_SIDES, LICENSE, MANIFEST, PACKAGE, PACKAGE_FILES};
use crate::manifest::Manifest;

// Of a package's file name.
pub const ENDING: &str = "ferristube";

const MANIFEST_NAME: &str = "manifest.json";
const CODE_NAME: &str = "code.wasm";
const ICON_NAME: &str = "icon.png";
const LICENSES: &str = "licenses/";

// The record at the end of a zip file, when it has no comment.
const END_SIGNATURE: [u8; 4] = *b"PK\x05\x06";
const END_LENGTH: usize = 22;

// Has passed every check but the ones of the code itself.
#[derive(Clone)]
pub struct Package {
    pub manifest: Manifest,
    // A square PNG.
    pub icon: Arc<[u8]>,
    // Their names and texts.
    pub licenses: Vec<(String, String)>,
    pub(crate) code: Arc<[u8]>,
    pub(crate) digest: String,
    pub(crate) data: Arc<[u8]>,
}

impl Package {
    pub fn open(path: &Path) -> Result<Self> {
        let mut data = Vec::new();
        File::open(path)?.take(PACKAGE + 1).read_to_end(&mut data)?;
        Self::read(data.into())
    }

    // Reads it from memory, so that nobody can swap the file between the checks and the use.
    pub fn read(data: Arc<[u8]>) -> Result<Self> {
        ensure!(data.len() as u64 <= PACKAGE, "the file is larger than {} MB", PACKAGE >> 20);
        let mut archive = ZipArchive::new(Cursor::new(&*data)).context("this isn't an extension, or it's damaged")?;
        ensure!(is_whole(&data, &mut archive)?, "the file was put together in a way that hides something");
        ensure!(archive.len() <= PACKAGE_FILES, "it holds more than {PACKAGE_FILES} files");

        let (mut manifest, mut code, mut icon, mut licenses) = (None, None, None, Vec::new());
        for index in 0..archive.len() {
            let mut file = archive.by_index(index).context("the file is damaged")?;
            let name = file.name().to_owned();
            if name == LICENSES {
                continue;
            }
            let is_packed_simply =
                matches!(file.compression(), CompressionMethod::Stored | CompressionMethod::Deflated);
            ensure!(file.is_file() && !file.encrypted() && is_packed_simply, "it holds something odd: {name:?}");
            match &*name {
                MANIFEST_NAME => manifest = Some(unpack(&mut file, MANIFEST, &name)?),
                CODE_NAME => code = Some(unpack(&mut file, CODE, &name)?),
                ICON_NAME => icon = Some(unpack(&mut file, ICON, &name)?),
                _ => {
                    let Some(license) = name.strip_prefix(LICENSES).filter(|name| is_file_name(name)) else {
                        bail!("it holds a file that doesn't belong there: {name:?}")
                    };
                    let text = String::from_utf8(unpack(&mut file, LICENSE, &name)?);
                    licenses.push((license.to_owned(), text.with_context(|| format!("{name} isn't text"))?));
                }
            }
        }

        let missing = |name: &str| format!("it has no {name}");
        let manifest = Manifest::read(&manifest.with_context(|| missing(MANIFEST_NAME))?)?;
        let code = code.with_context(|| missing(CODE_NAME))?;
        let icon = icon.with_context(|| missing(ICON_NAME))?;
        ensure!(is_icon(&icon), "its icon has to be a square PNG with {} to {} pixels", ICON_SIDES.0, ICON_SIDES.1);
        ensure!(!licenses.is_empty(), "it has no licence in {LICENSES}");
        let digest = Sha256::digest(&data).iter().map(|byte| format!("{byte:02x}")).collect();
        Ok(Self { manifest, icon: icon.into(), licenses, code: code.into(), digest, data })
    }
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
fn unpack(file: &mut impl Read, most: usize, name: &str) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    file.take(most as u64 + 1).read_to_end(&mut data).with_context(|| format!("{name} is damaged"))?;
    ensure!(data.len() <= most, "{name} is larger than {} KB", most >> 10);
    Ok(data)
}

fn is_file_name(name: &str) -> bool {
    let is_allowed = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_');
    (1..=80).contains(&name.len()) && !name.starts_with('.') && name.bytes().all(is_allowed)
}

fn is_icon(data: &[u8]) -> bool {
    let size = ImageReader::with_format(Cursor::new(data), ImageFormat::Png).into_dimensions();
    size.is_ok_and(|(width, height)| width == height && (ICON_SIDES.0..=ICON_SIDES.1).contains(&width))
}
