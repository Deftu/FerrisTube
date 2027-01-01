use anyhow::{Context, Result, anyhow, bail, ensure};
use semver::Version;
use serde::Deserialize;
use serde_json::{Value, from_slice, from_value};
use url::Url;

use crate::limits::{LABEL, SITES, TEXT};
use crate::permissions::Permissions;
use crate::settings::{SettingInfo, SettingKind, check, is_id, is_label};
use crate::site::is_safe;
use crate::text::{is_longer, is_plain};

const API: u64 = 1;
const APP: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    // The version of the interface.
    pub api: u64,
    // The oldest FerrisTube that it works with.
    pub app: Version,
    // Never changes, so that an update finds what it replaces.
    pub id: String,
    pub name: String,
    pub author: String,
    pub version: Version,
    pub description: String,
    // Of the code, by its SPDX name.
    pub license: String,
    pub website: Option<String>,
    #[serde(default)]
    pub permissions: Permissions,
    #[serde(default)]
    pub settings: Vec<SettingInfo>,
}

impl Manifest {
    pub fn read(data: &[u8]) -> Result<Self> {
        let value: Value = from_slice(data).map_err(|error| anyhow!("its manifest isn't valid JSON: {error}"))?;
        // Before everything else, because a newer manifest can have fields that this version doesn't know.
        check_age(&value)?;
        let manifest: Self = from_value(value).map_err(|error| anyhow!("its manifest is wrong: {error}"))?;
        manifest.check()?;
        Ok(manifest)
    }

    // The ids of the settings that hold a key.
    pub fn secrets(&self) -> impl Iterator<Item = &str> {
        let secrets = self.settings.iter().filter(|setting| matches!(setting.kind, SettingKind::Secret { .. }));
        secrets.map(|setting| setting.id.as_str())
    }

    fn check(&self) -> Result<()> {
        ensure!(is_id(&self.id) && self.id.len() >= 3, "\"{}\" can't be the id of an extension", self.id);
        for (what, label) in [("name", &self.name), ("author", &self.author), ("license", &self.license)] {
            ensure!(is_label(label), "its {what} is empty, or longer than {LABEL} characters");
        }
        let has_description = !self.description.trim().is_empty() && is_plain(&self.description);
        ensure!(has_description && !is_longer(&self.description, TEXT), "its description is empty or too long");
        if let Some(website) = &self.website {
            ensure!(Url::parse(website).is_ok_and(|url| is_safe(&url)), "its website has to start with https://");
        }
        ensure!(self.permissions.sites.len() <= SITES, "it wants to connect to more than {SITES} sites");
        self.permissions.request.check()?;
        let Permissions { playing, picture, .. } = self.permissions;
        ensure!(playing || !picture, "to see the video, its manifest has to ask for \"playing\" too");
        let slots = &self.permissions.slots;
        let is_repeated = slots.iter().enumerate().any(|(index, slot)| slots[..index].contains(slot));
        ensure!(!is_repeated, "its manifest names a slot twice");
        check(&self.settings)
    }
}

fn check_age(manifest: &Value) -> Result<()> {
    let app = manifest["app"].as_str().and_then(|app| Version::parse(app).ok());
    let app = app.context("its manifest doesn't say which FerrisTube it needs")?;
    let own = Version::parse(APP).context("reading FerrisTube's own version")?;
    ensure!(app <= own, "it needs FerrisTube {app} or newer, and this is {own}");
    match manifest["api"].as_u64() {
        Some(API) => Ok(()),
        Some(api) if api > API => bail!("it needs a newer FerrisTube"),
        _ => bail!("its manifest doesn't say which interface it uses"),
    }
}
