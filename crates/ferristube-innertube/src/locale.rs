use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};

use crate::api::YouTube;
use crate::json::{find, find_all, text};

// What the person has chosen for every request. YouTube itself decides on what is missing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Locale {
    pub language: Option<String>,
    pub region: Option<String>,
    pub is_restricted: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocaleChoice {
    pub code: String,
    pub name: String,
}

// What YouTube's own account menu offers.
#[derive(Clone, Debug)]
pub struct LocaleMenu {
    pub languages: Vec<LocaleChoice>,
    pub regions: Vec<LocaleChoice>,
    // The codes that the requests have now.
    pub language: String,
    pub region: String,
}

impl YouTube {
    // The one that the requests have now.
    pub async fn language(&self) -> Result<String> {
        Ok(self.config().await?.language.clone())
    }

    pub async fn locale_menu(&self) -> Result<LocaleMenu> {
        let config = self.config().await?;
        let response = self.web_as(&config, "account/account_menu", json!({})).await;
        let response = response.context("loading the languages and locations")?;
        let mut links = Vec::new();
        find_all(&response, "compactLinkRenderer", &mut links);
        // A row that opens a list has the whole list in it.
        let mut rows = Vec::new();
        for link in links {
            find_all(link, "compactLinkRenderer", &mut rows);
        }
        let languages = choices(&rows, "selectLanguageCommand", "hl");
        let regions = choices(&rows, "selectCountryCommand", "gl");
        ensure!(!languages.is_empty() && !regions.is_empty(), "YouTube's menu has no languages or locations");
        Ok(LocaleMenu { languages, regions, language: config.language.clone(), region: config.region.clone() })
    }
}

fn choices(rows: &[&Value], command: &str, code: &str) -> Vec<LocaleChoice> {
    let rows = rows.iter().filter_map(|row| {
        let code = find(&row["serviceEndpoint"], command)?[code].as_str()?.to_owned();
        Some(LocaleChoice { code, name: text(&row["title"])? })
    });
    rows.collect()
}
