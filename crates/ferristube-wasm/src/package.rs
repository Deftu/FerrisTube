use std::io::Cursor;
use std::path::Path;
use std::sync::Arc;

use anyhow::{Context, Result, ensure};
use ferristube_package::{Limits, is_file_name, load, unpack};
use image::{ImageFormat, ImageReader};
use sha2::{Digest, Sha256};

use crate::limits::{CODE, ICON, ICON_SIDES, LICENSE, MANIFEST, PACKAGE, PACKAGE_FILES};
use crate::manifest::Manifest;

// Of a package's file name.
pub const ENDING: &str = "ferristube";

const MANIFEST_NAME: &str = "manifest.json";
const CODE_NAME: &str = "code.wasm";
const ICON_NAME: &str = "icon.png";
const LICENSES: &str = "licenses/";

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
        Self::read(load(path, PACKAGE)?.into())
    }

    pub fn read(data: Arc<[u8]>) -> Result<Self> {
        ensure!(data.starts_with(b"PK"), "this isn't an extension, or it's damaged");
        let license = |name: &str| name.strip_prefix(LICENSES).filter(|name| is_file_name(name)).map(str::to_owned);
        let files = unpack(&data, &Limits { size: PACKAGE, files: PACKAGE_FILES }, |name| match name {
            MANIFEST_NAME => Some(MANIFEST),
            CODE_NAME => Some(CODE),
            ICON_NAME => Some(ICON),
            LICENSES => Some(0),
            _ => license(name).map(|_| LICENSE),
        })?;
        let (mut manifest, mut code, mut icon, mut licenses) = (None, None, None, Vec::new());
        for (name, content) in files {
            match &*name {
                MANIFEST_NAME => manifest = Some(content),
                CODE_NAME => code = Some(content),
                ICON_NAME => icon = Some(content),
                _ => {
                    let text = String::from_utf8(content).with_context(|| format!("{name} isn't text"))?;
                    licenses.extend(license(&name).map(|license| (license, text)));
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

fn is_icon(data: &[u8]) -> bool {
    let size = ImageReader::with_format(Cursor::new(data), ImageFormat::Png).into_dimensions();
    size.is_ok_and(|(width, height)| width == height && (ICON_SIDES.0..=ICON_SIDES.1).contains(&width))
}
